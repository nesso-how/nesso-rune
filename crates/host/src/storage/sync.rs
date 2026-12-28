//! The same document on several computers, through a folder that a service shares.

mod exchange;
mod file;
mod folder;
#[cfg(test)]
mod tests;

pub(super) use exchange::Tell;
pub use exchange::{Delay, Linked, Status, Trouble};

use super::{
    Message, Storage,
    backup::{has, text},
    database::{Change, new_computer},
};
use crate::{Error, ErrorCode, display_path};
use exchange::{Arrival, Event, Exchange, Writes, computer_name, link, on_disk};
use file::{Group, Unreadable};
use folder::{Found, look};
use nesso_core::{Computer, Id, MOST_AHEAD, Marked, Name, RecordType, Seen, check_date};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io, mem,
    path::Path,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// How many records are taken in at once: the window waits for them.
const PART: usize = 500;
/// How many pairs of lines are compared in the time that a record takes.
const PAIRS: usize = 6_000;

/// What to do when both this document and the shared folder have something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The one in the folder takes the place of this, after a backup.
    UseFolder,
    /// They become one document.
    AddMine,
}

/// The thread that exchanges files, seen from the document.
pub(super) struct Running {
    events: Sender<Event>,
    arrivals: Receiver<Arrival>,
    /// What is being taken in, a part at a time.
    arriving: Option<Arrival>,
    /// Fewer than [`PART`] in some tests.
    part: usize,
    writes: Writes,
    thread: Option<JoinHandle<()>>,
}

/// How long leaving a folder that doesn't answer can take.
pub const LONGEST_WAIT: Duration = Duration::from_secs(2);

impl Running {
    pub fn finish(self, wait: Duration) {
        let (done, finished) = channel();
        self.events.send(Event::Close(done)).ok();
        // The folder can take for ever, so nobody waits for the thread itself.
        finished.recv_timeout(wait).ok();
    }
}

impl Storage {
    /// From now on exchanges files with the shared folder, if there is one, and says how it goes,
    /// from another thread. Nothing is read or written there without this.
    pub fn watch(&mut self, on_status: impl Fn(&Status) + Send + Sync + 'static) {
        self.watcher = Some(Arc::new(on_status));
        self.start();
    }

    fn start(&mut self) {
        if let (Some(tell), None) = (&self.watcher, &self.exchange) {
            let (mut exchange, inbox) = self.prepare(tell.clone());
            let thread = thread::Builder::new().name("sync".into()).spawn(move || {
                exchange.name = computer_name();
                exchange.run(inbox);
            });
            // Without it nothing is exchanged, and the document is saved all the same.
            if let Some(running) = &mut self.exchange {
                running.thread = thread.ok();
            }
        }
    }

    fn prepare(&mut self, tell: Tell) -> (Exchange, Receiver<Event>) {
        let ((events, inbox), (hand, arrivals)) = (channel(), channel());
        let writes = Writes::new(self.queue.clone());
        self.exchange = Some(Running {
            events,
            arrivals,
            arriving: None,
            part: PART,
            writes: writes.clone(),
            thread: None,
        });
        let exchange = Exchange::new(writes, hand, self.clock.clone(), tell);
        (exchange, inbox)
    }

    /// Stops exchanging, while something else is done with the folder or the document's id.
    fn pause(&mut self) {
        self.finish_arriving();
        if let Some(Running { events, thread, .. }) = self.exchange.take() {
            drop(events);
            thread.map(JoinHandle::join);
        }
    }

    pub(super) fn tell_exchange(&self) {
        self.tell(Event::Changed);
    }

    fn tell(&self, event: Event) {
        if let Some(running) = &self.exchange {
            running.events.send(event).ok();
        }
    }

    /// Takes in a part of what arrived, small enough for the UI thread, and returns what had been
    /// deleted and came back, with who had changed it: another part can still take it away. `None`
    /// once there is nothing more. The document is valid after each. Not while someone is writing:
    /// it drops the undo steps of what it changes.
    pub fn receive(&mut self) -> Option<Vec<(Id, Computer)>> {
        let mut returned = mem::take(&mut self.returned);
        let arrival = self.exchange.as_mut().and_then(|running| {
            running
                .arriving
                .take()
                .or_else(|| running.arrivals.try_recv().ok())
        });
        let Some(arrival) = arrival else {
            return (!returned.is_empty()).then_some(returned);
        };
        let taken = match arrival {
            Arrival::NewComputer { after } => self.become_another(after).map(|()| None),
            Arrival::Records { groups, seen, done } => {
                self.take_in(groups, seen, done, &mut returned)
            }
        };
        let result = match taken {
            Ok(Some(rest)) => {
                if let Some(running) = &mut self.exchange {
                    running.arriving = Some(rest);
                }
                return Some(returned);
            }
            Ok(None) => Ok(()),
            Err(error) => Err(error.message),
        };
        self.tell(Event::Taken(result));
        Some(returned)
    }

    /// Takes in the rest of a file of which there is a part. Before any change, because a deletion
    /// says up to when its author had seen each computer: of half a file nobody can say it, and what
    /// hangs from a deleted record and wasn't here yet would go with it.
    pub(crate) fn finish_arriving(&mut self) {
        while self
            .exchange
            .as_ref()
            .is_some_and(|it| it.arriving.is_some())
        {
            self.returned = self.receive().unwrap_or_default();
        }
    }

    /// Returns what is left.
    fn take_in(
        &mut self,
        mut groups: Vec<Group>,
        seen: Seen,
        done: Box<Change>,
        returned: &mut Vec<(Id, Computer)>,
    ) -> Result<Option<Arrival>, Error> {
        let now = (self.clock)();
        let (mut ids, mut changes) = (BTreeSet::new(), Vec::new());
        let mut room = self.exchange.as_ref().map_or(PART, |it| it.part);
        let mut merge = |storage: &mut Self, seen: &Seen, records| {
            let merged = storage.document_mut().merge(Some(now), seen, records)?;
            returned.extend(merged.returned);
            ids.extend(merged.ids);
            Ok::<_, Error>(())
        };
        let mut result = Ok(());
        while room > 0 && !groups.is_empty() && result.is_ok() {
            let Group {
                name,
                declared,
                records,
            } = &mut groups[0];
            let mut left = records.len();
            while room > 0 && left > 0 {
                left -= 1;
                let (id, marked) = &records[left];
                room = room.saturating_sub(self.weight(id, marked));
            }
            let part = records.split_off(left);
            let known = self.document.record_type(name).ok().cloned();
            if known.as_ref().is_some_and(|known| known != declared) {
                if matches!(*done, Change::Waited(..)) {
                    // Declared anew in the meantime: it goes on waiting.
                    return Ok(None);
                }
                // It is passed on, and merged only later.
                let dates = part.iter().flat_map(|it| it.1.times()).map(|it| it.1);
                result =
                    check_date(dates.max().unwrap_or_default(), Some(now)).map_err(Error::from);
                if result.is_ok() {
                    changes.extend(wait(name, declared, part));
                }
            } else {
                if known.is_none() {
                    let document = self.document_mut();
                    result = document
                        .declare(now, name.clone(), declared.clone())
                        .map(|_| changes.push(Change::Declare(name.clone(), declared.clone())))
                        .map_err(Error::from);
                }
                let part = part.into_iter().collect();
                result = result.and_then(|()| merge(self, &Seen::new(), part));
            }
            if records.is_empty() {
                groups.remove(0);
            }
        }
        if groups.is_empty() && result.is_ok() {
            result = merge(self, &seen, BTreeMap::new());
        }
        let left = match &result {
            Ok(()) if !groups.is_empty() => Some(Arrival::Records { groups, seen, done }),
            Ok(()) => {
                changes.push(*done);
                None
            }
            // What was taken in before the mistake is valid, and stays.
            Err(_) => None,
        };
        self.write_with(ids.into_iter().collect(), changes);
        result.map(|()| left)
    }

    /// How many records take as long as this: the lines of a note written here too are compared.
    fn weight(&self, id: &Id, marked: &Marked) -> usize {
        let lines = |marked: &Marked| -> usize {
            let texts = marked.note.versions.values();
            let texts = texts.filter_map(|it| it.text.as_deref());
            texts.map(|text| text.split('\n').count()).sum()
        };
        let here = self.document.marked().get(id).map_or(0, lines);
        1 + here.saturating_mul(lines(marked)) / PAIRS
    }

    /// Two copies of the document wrote as one computer. From now on this is another, and so is what
    /// it wrote after the last time the folder is sure to have it.
    fn become_another(&mut self, after: i64) -> Result<(), Error> {
        let own = self.document.computer().clone();
        self.hand_over([(own, (after, new_computer()?))].into(), None, Vec::new());
        Ok(())
    }

    fn hand_over(
        &mut self,
        to: BTreeMap<Computer, (i64, Computer)>,
        now: Option<i64>,
        mut waiting: Vec<Group>,
    ) {
        let records = waiting.iter_mut().flat_map(|it| &mut it.records);
        let mut records: Vec<_> = records.map(|it| &mut it.1).collect();
        let ids = self.document_mut().hand_over(&to, now, &mut records);
        let own = self.document.computer().clone();
        let mut changes = vec![Change::NoneSeen, Change::Move(own, None)];
        for Group {
            name,
            declared,
            records,
        } in waiting
        {
            // Or they would be joined with what they were.
            changes.push(Change::Waited(name.clone(), declared.clone()));
            changes.extend(wait(&name, &declared, records));
        }
        self.write_with(ids, changes);
    }

    /// Shares the document through this folder, also in place of another one. If both have
    /// something and there is no `choice`, it changes nothing and returns the names of the computers
    /// that have the one in the folder, to ask the person.
    ///
    /// It waits for the folder, so never use it on the UI thread. Nor the three functions below.
    pub fn link(
        &mut self,
        folder: &Path,
        choice: Option<Choice>,
    ) -> Result<Option<Vec<String>>, Error> {
        let path = text(folder)?.to_owned();
        if !folder.is_dir() {
            return Err(no_folder(folder));
        }
        self.paused(|storage| {
            // First, because what is still in memory must not come after.
            let query = "SELECT id, EXISTS (SELECT 1 FROM waiting) FROM document";
            let (document, waits): (String, bool) = storage.on_disk(move |db| {
                Ok(db.query_row(query, [], |row| Ok((row.get(0)?, row.get(1)?)))?)
            })?;
            let mut changes = vec![Change::Link(Some(path))];
            let found = look(folder, storage.document.computer(), &document)?;
            if let Some(Found {
                id,
                names,
                is_empty,
            }) = found
                && id != document
            {
                let mut types = storage.document.types();
                let has_records = waits || types.any(|(name, _)| has(&storage.document, name));
                drop(types);
                let choice = if !has_records {
                    Choice::UseFolder
                } else if is_empty {
                    Choice::AddMine
                } else if let Some(choice) = choice {
                    if choice == Choice::UseFolder {
                        let (answer, kept) = channel();
                        storage.send(Message::Keep(answer));
                        kept.recv().expect(super::ALIVE)?;
                    }
                    choice
                } else {
                    return Ok(Some(names));
                };
                changes.extend(storage.adopt(folder, id, choice)?);
            }
            storage.send(Message::Write(changes));
            storage.is_saved()?;
            Ok(None)
        })
    }

    /// Makes this the document with that id, on a new computer: what it had sent in the folder was of
    /// another document. Returns what to write together with the folder: with that of before, it
    /// would seem to be of another document.
    fn adopt(&mut self, folder: &Path, id: String, choice: Choice) -> Result<[Change; 2], Error> {
        self.leave(folder)?;
        let computer = new_computer()?;
        let document = self.document_mut();
        let empty = choice == Choice::UseFolder;
        if empty {
            document.start_over(computer.clone());
            self.changes += 1;
            self.returned.clear();
        } else {
            document.move_to(computer.clone());
        }
        Ok([Change::Adopt(id, empty), Change::Move(computer, None)])
    }

    /// Takes away what this computer wrote in the folder.
    fn leave(&self, folder: &Path) -> Result<(), Error> {
        match fs::remove_dir_all(folder.join(&**self.document.computer())) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// Stops sharing it. The document and the folder stay as they are.
    pub fn unlink(&mut self) -> Result<(), Error> {
        self.unlink_within(LONGEST_WAIT)
    }

    fn unlink_within(&mut self, wait: Duration) -> Result<(), Error> {
        self.finish_arriving();
        if let Some(running) = self.exchange.take() {
            drop(running.events);
            // The folder can take for ever. After this its thread can't write in the document any
            // more, and only a file it was sending can still arrive, as after a crash.
            while running.arrivals.recv_timeout(wait).is_ok() {}
            running.writes.stop();
        }
        self.send(Message::Write(vec![Change::Link(None)]));
        let saved = self.is_saved();
        self.start();
        saved
    }

    /// Sends the whole document, for a computer that can't read some file of this one.
    pub fn send_everything(&self) {
        self.tell(Event::SendAll);
    }

    /// Takes in what is left from a computer and puts it in a full file before removing its folder.
    pub fn remove_computer(&mut self, computer: &Computer) -> Result<(), Error> {
        if computer == self.document.computer() {
            return Err(Error::new(
                ErrorCode::InvalidParameter,
                "Choose another synced computer",
            ));
        }
        self.paused(|storage| {
            let mut exchange = Exchange::new(
                Writes::new(storage.queue.clone()),
                channel().0,
                storage.clock.clone(),
                Arc::new(|_| {}),
            );
            exchange.name = computer_name();
            exchange.save_for_removal(storage, computer)?.delete()
        })
    }

    /// After the clock was far ahead: writes again, with the date of now, all that is dated later
    /// than the others accept, whoever wrote it. Only when the clock is right.
    pub fn write_again(&mut self) -> Result<(), Error> {
        let now = (self.clock)();
        self.paused(|storage| {
            // First, because what is still in memory must not come after.
            let waiting = storage.on_disk(|db| file::waiting(db, ""))?;
            let limit = now.saturating_add(MOST_AHEAD);
            let seen = storage.document.seen().iter().map(|(it, time)| (it, *time));
            let records = waiting.iter().flat_map(|it| &it.records);
            let times = seen.chain(records.flat_map(|it| it.1.times()));
            let ahead = times.filter(|it| it.1 > limit).map(|it| it.0.clone());
            let mut to = BTreeMap::new();
            for computer in ahead.collect::<BTreeSet<_>>() {
                to.insert(computer, (limit, new_computer()?));
            }
            if to.is_empty() {
                return Ok(());
            }
            if let Some(folder) = storage.on_disk(link)?.folder {
                if !folder.is_dir() {
                    return Err(no_folder(&folder));
                }
                // The others can't read it. All of it comes again.
                storage.leave(&folder)?;
            }
            let own = storage.document.computer().clone();
            to.insert(own, (limit, new_computer()?));
            storage.hand_over(to, Some(now), waiting);
            storage.is_saved()
        })
    }

    fn paused<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        self.pause();
        let result = run(self);
        self.start();
        result
    }

    fn is_saved(&self) -> Result<(), Error> {
        self.saved().recv().expect(super::ALIVE)
    }

    fn on_disk<T: Send + 'static>(
        &self,
        run: impl FnOnce(&rusqlite::Connection) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        on_disk(&self.queue, run)
    }
}

fn wait(
    name: &Name,
    declared: &RecordType,
    records: Vec<(Id, Marked)>,
) -> impl Iterator<Item = Change> {
    let records = records.into_iter();
    records.map(|(id, marked)| Change::Wait(name.clone(), declared.clone(), id, marked))
}

fn no_folder(folder: &Path) -> Error {
    Error::because(ErrorCode::NoSharedFolder, folder.display(), |_| {
        let path = display_path(folder);
        format!("The shared folder, {path}, isn't there; connect its disk, or choose another")
    })
}

fn not_ready(error: Unreadable) -> Error {
    match error {
        Unreadable::Newer => Error::new(
            ErrorCode::NewerFormat,
            "This folder was written by a newer Nesso; update this one to use it",
        ),
        Unreadable::Partial => Error::new(
            ErrorCode::FolderNotReady,
            "The files of the other computers haven't arrived yet; try again in a moment",
        ),
        Unreadable::Damaged(reason) => {
            Error::because(ErrorCode::FolderNotReady, reason, |reason| {
                format!(
                    "The files in this folder can't be read ({reason}); have the other computer send \
                 everything again"
                )
            })
        }
    }
}
