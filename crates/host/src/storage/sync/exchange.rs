//! The shared folder, and the thread that reads and writes it: a service such as iCloud Drive can
//! block for as long as a download takes. The document stays with [`Storage`](super::Storage),
//! which is handed what arrives, and only what is on disk is sent.

use super::{
    super::{Clock, Message, database},
    Storage,
    file::{self, Group, Head, Unreadable},
    folder::{Entry, Files, Stamp, check_placeholders, elected, list, open, stamp, write},
    no_folder, not_ready,
};
use crate::{Error, commands::new_id, error::disk};
use nesso_core::{Computer, MOST_AHEAD, Name, Seen};
use rusqlite::{Connection, params};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, Instant},
};

/// How long nothing must change before sending, and the longest that a change waits.
pub const QUIET: i64 = 5_000;
const LONGEST: i64 = 60_000;
/// How often the folder is read.
const POLL: i64 = 10_000;
/// A new full file comes when those after the last are larger than it and than this, or this many.
const WORTH_FULL: u64 = 64 << 10;
const MOST_FILES: usize = 1_000;

/// How things are with the shared folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Empty if there is none.
    pub folder: PathBuf,
    /// The last completed check, on this computer's clock.
    pub checked: Option<i64>,
    /// Why nothing is exchanged. Everything else goes on.
    pub trouble: Option<Trouble>,
    /// There are changes to send.
    pub sending: bool,
    /// Something arrived: call [`Storage::receive`](super::Storage::receive) when nobody is writing.
    pub arrived: bool,
    /// The others.
    pub computers: Vec<Linked>,
    /// The last change on this computer.
    pub local_last: Option<i64>,
    /// How many records of each type wait for the plugin with their declaration.
    pub waiting: Vec<(Name, usize)>,
    /// Why what waited for a declaration that is now the one here can't be taken in. It goes on
    /// waiting, and is tried again.
    pub rejected: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    FolderMissing,
    /// The folder is of another document: [`Storage::link`](super::Storage::link) says of whom, and
    /// what can be done.
    OtherDocument,
    /// What was written here is dated too far ahead for the others. Either the clock was ahead then
    /// or it is behind now, and then [`Storage::write_again`](super::Storage::write_again) would
    /// bring back what was deleted: the person must check the clock before.
    ClockAhead,
    Failed(Error),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Linked {
    pub id: Computer,
    /// Empty if no file of it could be read.
    pub name: String,
    /// The date of its last change that arrived here.
    pub last: Option<i64>,
    pub delay: Option<Delay>,
}

/// Why nothing more arrives from a computer.
#[derive(Clone, Debug, PartialEq)]
pub enum Delay {
    Waiting,
    NewerNesso,
    /// Until it sends everything again.
    Damaged {
        file: i64,
        reason: String,
    },
    /// Its file is dated up to then, too far ahead of the clock here. Either can be wrong.
    Clock(i64),
    /// This one, which has another name in it.
    OtherDocument {
        document: String,
        name: String,
    },
}

/// Called, from this thread, when the status changes.
pub type Tell = Arc<dyn Fn(&Status) + Send + Sync>;

pub enum Event {
    Changed,
    /// What was handed over is in the document, or why it can't be.
    Taken(Result<(), String>),
    SendAll,
    /// Sends what is left, and says when it is done.
    Close(Sender<()>),
}

pub enum Arrival {
    Records {
        groups: Vec<Group>,
        seen: Seen,
        /// To write with the last of them.
        done: Box<database::Change>,
    },
    /// The folder shows that another copy writes as this computer. Up to this time what it wrote is
    /// there.
    NewComputer { after: i64 },
}

/// What was handed over and isn't in the document yet: only one thing at a time.
enum Handed {
    Nothing,
    /// With what the file was when it was read.
    File(Computer, i64, Stamp),
    Waiting,
    NewComputer,
}

#[derive(Clone, Copy)]
enum Sending {
    Nothing,
    Since { first: i64, last: i64 },
}

impl Sending {
    fn now(now: i64) -> Self {
        Self::Since {
            first: now - LONGEST,
            last: now,
        }
    }

    fn changed(self, now: i64) -> Self {
        let first = match self {
            Self::Nothing => now,
            Self::Since { first, .. } => first,
        };
        Self::Since { first, last: now }
    }

    fn due(self) -> i64 {
        match self {
            Self::Nothing => i64::MAX,
            Self::Since { first, last } => (first + LONGEST).min(last + QUIET),
        }
    }
}

/// What the thread writes in the document, until it is told to stop.
#[derive(Clone)]
pub struct Writes(Arc<Mutex<Option<Sender<Message>>>>);

impl Writes {
    pub fn new(queue: Sender<Message>) -> Self {
        Self(Arc::new(Mutex::new(Some(queue))))
    }

    /// Whoever holds it writes before it stops, never after.
    fn hold(&self) -> MutexGuard<'_, Option<Sender<Message>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn stop(&self) {
        self.hold().take();
    }
}

pub struct Exchange {
    writes: Writes,
    arrivals: Sender<Arrival>,
    clock: Clock,
    tell: Tell,
    told: Option<Status>,
    trouble: Option<Trouble>,
    computers: Vec<Linked>,
    /// What the others see this computer as.
    pub name: String,
    link: Link,
    seen: Seen,
    /// The last file read of each, and the name in it.
    read: BTreeMap<Computer, (i64, String)>,
    waiting: Vec<(Name, usize)>,
    rejected: Option<String>,
    /// Files that can't be used while they stay as they are.
    refused: BTreeMap<(Computer, i64), (Stamp, Delay)>,
    handed: Handed,
    sending: Sending,
    /// All of it, not only what is new.
    all: bool,
    poll: i64,
    checked: Option<i64>,
}

pub(super) struct Removal {
    folder: PathBuf,
    computer: Computer,
    before: BTreeMap<PathBuf, Stamp>,
    last: i64,
}

impl Removal {
    pub(super) fn delete(self) -> Result<(), Error> {
        let files = list(&self.folder)?
            .remove(&self.computer)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let path = self.folder.join(&*self.computer);
        check_placeholders(&path, self.last)?;
        if files.values().any(|entry| {
            let now = stamp(&entry.path);
            now.is_none() || self.before.get(&entry.path) != Some(&now)
        }) {
            return Err(io::Error::other("the computer's files changed during removal").into());
        }
        // A computer that still writes after this check will send everything again.
        fs::remove_dir_all(path)?;
        Ok(())
    }
}

/// What the document knows of the folder.
#[derive(Clone, Default)]
pub struct Link {
    pub folder: Option<PathBuf>,
    document: String,
    computer: Computer,
    number: i64,
    mark: String,
    next: String,
    /// Up to when what was written here is in the last file, and in the one before.
    sent: i64,
    before: i64,
}

pub fn link(db: &Connection) -> Result<Link, Error> {
    let query = "SELECT folder, id, computer, number, mark, next, sent, before
        FROM document, link";
    Ok(db.query_row(query, [], |row| {
        Ok(Link {
            folder: row.get::<_, Option<String>>(0)?.map(PathBuf::from),
            document: row.get(1)?,
            computer: row.get::<_, String>(2)?.into(),
            number: row.get(3)?,
            mark: row.get(4)?,
            next: row.get(5)?,
            sent: row.get(6)?,
            before: row.get(7)?,
        })
    })?)
}

/// Runs this on the thread that writes, once what is waiting is on disk. It fails while that can't
/// be saved: what is on disk is then old, and whoever found nothing new wouldn't look again.
pub fn on_disk<T: Send + 'static>(
    writer: &Sender<Message>,
    run: impl FnOnce(&Connection) -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let (answer, result) = channel();
    let run = move |db: &Connection| drop(answer.send(run(db)));
    let closed = || disk("the document was closed");
    let (asked, saved) = channel();
    let messages = [Message::Save(asked), Message::Do(Box::new(run))];
    let sent = messages.into_iter().try_for_each(|it| writer.send(it));
    sent.map_err(|_| closed())?;
    saved.recv().map_err(|_| closed())??;
    result.recv().map_err(|_| closed())?
}

impl Exchange {
    pub fn new(writes: Writes, arrivals: Sender<Arrival>, clock: Clock, tell: Tell) -> Self {
        Self {
            writes,
            arrivals,
            clock,
            tell,
            told: None,
            trouble: None,
            computers: Vec::new(),
            name: String::new(),
            link: Link::default(),
            seen: Seen::new(),
            read: BTreeMap::new(),
            waiting: Vec::new(),
            rejected: None,
            refused: BTreeMap::new(),
            handed: Handed::Nothing,
            sending: Sending::now(0),
            all: false,
            poll: 0,
            checked: None,
        }
    }

    pub(super) fn save_for_removal(
        &mut self,
        storage: &mut Storage,
        computer: &Computer,
    ) -> Result<Removal, Error> {
        self.load()?;
        let folder = self
            .link
            .folder
            .clone()
            .ok_or_else(|| no_folder(Path::new("")))?;
        let files = list(&folder)?
            .remove(computer)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let before = files
            .values()
            .map(|it| (it.path.clone(), stamp(&it.path)))
            .collect();
        let target = BTreeMap::from([(computer.clone(), files)]);
        while let Some((_, mut arrival)) = self.look(&target) {
            while let Arrival::Records { groups, seen, done } = arrival {
                let mut returned = Vec::new();
                let part = storage.take_in(groups, seen, done, &mut returned);
                storage.returned.extend(returned);
                let Some(rest) = part? else { break };
                arrival = rest;
            }
            self.load()?;
        }
        // `look` can also mark files as read without handing anything over.
        self.load()?;
        let last = self.read.get(computer).map_or(0, |it| it.0);
        check_placeholders(&folder.join(&**computer), last)?;
        if let Some(delay) = self.delay(computer, &target[computer]) {
            return Err(not_ready(match delay {
                Delay::Waiting => Unreadable::Partial,
                Delay::NewerNesso => Unreadable::Newer,
                Delay::Damaged { reason, .. } => Unreadable::Damaged(reason),
                Delay::Clock(_) => Unreadable::Damaged("its clock is too far ahead".into()),
                Delay::OtherDocument { .. } => {
                    Unreadable::Damaged("it belongs to another document".into())
                }
            }));
        }
        if self.seen.values().any(|time| *time > self.latest_allowed()) {
            return Err(not_ready(Unreadable::Damaged(
                "check the date on this computer first".into(),
            )));
        }
        self.all = true;
        let own = list(&folder)?
            .remove(&self.link.computer)
            .unwrap_or_default();
        self.send(&folder, &own)?;
        if self.all {
            return Err(not_ready(Unreadable::Partial));
        }
        // The full file's directory may itself have just been created.
        super::super::backup::sync(&folder)?;
        Ok(Removal {
            folder,
            computer: computer.clone(),
            before,
            last,
        })
    }

    fn on_disk<T: Send + 'static>(
        &self,
        run: impl FnOnce(&Connection) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let writer = self.writes.hold();
        let writer = writer.as_ref();
        on_disk(writer.ok_or_else(|| disk("the folder was left"))?, run)
    }

    /// Runs until it is told to close, or nobody can. Without a folder there is nothing to do.
    pub fn run(mut self, inbox: Receiver<Event>) {
        let start = Instant::now();
        let now = || i64::try_from(start.elapsed().as_millis()).unwrap_or(i64::MAX);
        let mut event = None;
        loop {
            match event {
                Some(Event::Close(done)) => {
                    self.finish();
                    done.send(()).ok();
                    return;
                }
                event => self.step(event, now()),
            }
            let is_loaded = !self.link.document.is_empty();
            if is_loaded && self.link.folder.is_none() {
                return;
            }
            let wait = u64::try_from(self.due() - now()).unwrap_or_default();
            event = match inbox.recv_timeout(Duration::from_millis(wait)) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
        }
    }

    /// When there is something to do again.
    pub fn due(&self) -> i64 {
        self.poll.min(self.sending.due())
    }

    /// `now` is in milliseconds, from any start.
    pub fn step(&mut self, event: Option<Event>, now: i64) {
        match event {
            Some(Event::Changed) => self.sending = self.sending.changed(now),
            Some(Event::SendAll) => {
                self.all = true;
                self.sending = Sending::now(now);
            }
            Some(Event::Taken(result)) => self.taken(result, now),
            Some(Event::Close(_)) | None => {}
        }
        if self.due() <= now {
            self.trouble = match self.exchange(now) {
                Ok(trouble) => trouble,
                Err(error) => Some(Trouble::Failed(error)),
            };
            self.checked = self.link.folder.as_ref().map(|_| (self.clock)());
            self.poll = self.poll.max(now + POLL);
            if self.sending.due() <= now {
                // It couldn't: later.
                self.sending = Sending::Nothing.changed(now);
            }
        }
        self.report();
    }

    /// Only after a file can there be more to take in at once. The rest waits for the next look: if
    /// it couldn't be saved, or isn't valid, it is the same again.
    fn taken(&mut self, result: Result<(), String>, now: i64) {
        let handed = std::mem::replace(&mut self.handed, Handed::Nothing);
        let (computer, number, stamp) = match handed {
            Handed::File(computer, number, stamp) => (computer, number, stamp),
            Handed::Waiting => {
                self.rejected = result.err();
                return;
            }
            Handed::Nothing | Handed::NewComputer => return,
        };
        match result {
            Ok(()) => {
                self.read.entry(computer).or_default().0 = number;
            }
            Err(reason) => {
                let file = number;
                self.refuse(&computer, number, stamp, Delay::Damaged { file, reason });
            }
        }
        self.poll = now;
    }

    /// What the disk knows. The files read are remembered here too, if it is late.
    fn load(&mut self) -> Result<(), Error> {
        let (link, seen, read, waiting) = self.on_disk(|db| {
            let (mut read, mut waiting) = (Vec::new(), Vec::new());
            file::each(db, "SELECT computer, number, name FROM read", |row| {
                let computer: Computer = row.get::<_, String>(0)?.into();
                read.push((computer, (row.get(1)?, row.get(2)?)));
                Ok(())
            })?;
            let query = "SELECT type, count(*) FROM waiting GROUP BY type";
            file::each(db, query, |row| {
                let count = usize::try_from(row.get::<_, i64>(1)?).unwrap_or_default();
                waiting.push((row.get::<_, String>(0)?.into(), count));
                Ok(())
            })?;
            Ok((link(db)?, database::seen(db)?, read, waiting))
        })?;
        (self.link, self.seen, self.waiting) = (link, seen, waiting);
        for (computer, (number, name)) in read {
            let known = self.read.entry(computer).or_default();
            *known = (known.0.max(number), name);
        }
        Ok(())
    }

    fn exchange(&mut self, now: i64) -> Result<Option<Trouble>, Error> {
        self.load()?;
        let Some(folder) = self.link.folder.clone() else {
            return Ok(None);
        };
        // Never made here: it would hide that the disk isn't there.
        if !folder.is_dir() {
            return Ok(Some(Trouble::FolderMissing));
        }
        let mut others = list(&folder)?;
        let own = others.remove(&self.link.computer).unwrap_or_default();
        let ready = self.look(&others);
        self.computers = self.computers(&others);
        if self.is_lost(!own.is_empty()) {
            return Ok(Some(Trouble::OtherDocument));
        }
        if let Handed::Nothing = self.handed {
            if let Some((handed, arrival)) = ready {
                self.hand(handed, arrival);
            } else if !self.waiting.is_empty()
                && let Some(group) = self.on_disk(file::arrived)?
            {
                let done = database::Change::Waited(group.name.clone(), group.declared.clone());
                let (groups, seen) = (vec![group], Seen::new());
                self.hand(
                    Handed::Waiting,
                    Arrival::Records {
                        groups,
                        seen,
                        done: Box::new(done),
                    },
                );
            } else {
                self.rejected = None;
            }
        }
        let limit = self.latest_allowed();
        if self.seen.values().any(|time| *time > limit) {
            return Ok(Some(Trouble::ClockAhead));
        }
        // The first time, and also when someone else deleted its files or wrote some.
        let last = own.keys().next_back().copied().unwrap_or_default();
        if last == 0 || last != self.link.number {
            self.sending = Sending::now(now);
        }
        if self.sending.due() <= now {
            self.report();
            self.send(&folder, &own)?;
        }
        Ok(None)
    }

    fn hand(&mut self, handed: Handed, arrival: Arrival) {
        self.handed = handed;
        // Also if the status looks the same, with something else that arrived.
        self.told = None;
        self.arrivals.send(arrival).ok();
    }

    /// The first file to take in, if nothing is being taken. What can't be used is refused until it
    /// changes.
    fn look(&mut self, others: &BTreeMap<Computer, Files>) -> Option<(Handed, Arrival)> {
        let mut ready = None;
        for (computer, files) in others {
            let known = self.read.contains_key(computer);
            // Of a new one, whether it has this document is needed at once.
            if known && (ready.is_some() || !matches!(self.handed, Handed::Nothing)) {
                continue;
            }
            while let Some(number) = self.next(computer, files) {
                let Entry { full, path } = &files[&number];
                // Before reading it: the service can complete it in the meantime.
                let stamp = stamp(path);
                let read = open(path).map_err(|error| delay(error, number));
                let read = read.and_then(|text| {
                    let (head, groups) = self.check(&text, computer, number, *full)?;
                    // One that has only what the files before had. Not a full one: it can also have
                    // a part of a file that whoever sends it couldn't finish.
                    let has = |(it, time): (&Computer, &i64)| self.seen.get(it) >= Some(time);
                    if ready.is_some() || known && !full && head.seen.iter().all(has) {
                        return Ok((head, None));
                    }
                    let groups = file::read_groups(groups).map_err(Unreadable::Damaged);
                    Ok((head, Some(groups.map_err(|error| delay(error, number))?)))
                });
                let (Head { name, seen, .. }, groups) = match read {
                    Ok(it) => it,
                    Err(delay) => {
                        self.refuse(computer, number, stamp, delay);
                        continue;
                    }
                };
                let done = database::Change::Read(computer.clone(), number, name.clone());
                if let Some(groups) = groups {
                    let handed = Handed::File(computer.clone(), number, stamp);
                    ready = Some((
                        handed,
                        Arrival::Records {
                            groups,
                            seen,
                            done: Box::new(done),
                        },
                    ));
                } else if known {
                    if let Some(writer) = &*self.writes.hold() {
                        writer.send(Message::Write(vec![done])).ok();
                    }
                    self.read.insert(computer.clone(), (number, name));
                    continue;
                }
                break;
            }
        }
        ready
    }

    /// The file after the last read or, if it isn't there or can't be used, the latest full one.
    fn next(&self, computer: &Computer, files: &Files) -> Option<i64> {
        let last = self.read.get(computer).map_or(0, |it| it.0);
        let good = |it: &(&i64, &Entry)| self.refused(computer, *it.0, it.1).is_none();
        let next = files.get_key_value(&(last + 1));
        let next = next.filter(good);
        let full = || files.range(last + 1..).rfind(|it| it.1.full && good(it));
        next.or_else(full).map(|(number, _)| *number)
    }

    fn refuse(&mut self, computer: &Computer, number: i64, stamp: Stamp, delay: Delay) {
        let key = (computer.clone(), number);
        self.refused.insert(key, (stamp, delay));
    }

    fn refused(&self, computer: &Computer, number: i64, entry: &Entry) -> Option<&Delay> {
        let (known, delay) = self.refused.get(&(computer.clone(), number))?;
        let corrected = matches!(delay, Delay::Clock(time) if *time <= self.latest_allowed());
        (*known == stamp(&entry.path) && !corrected).then_some(delay)
    }

    fn latest_allowed(&self) -> i64 {
        (self.clock)().saturating_add(MOST_AHEAD)
    }

    fn check<'a>(
        &self,
        text: &'a str,
        computer: &Computer,
        number: i64,
        full: bool,
    ) -> Result<(Head, &'a str), Delay> {
        let (head, groups) = file::read_head(text).map_err(|error| delay(error, number))?;
        if (&head.computer, head.number, head.full) != (computer, number, full) {
            let reason = "it isn't the file that its name says".into();
            return Err(delay(Unreadable::Damaged(reason), number));
        }
        if head.document != self.link.document {
            let Head { document, name, .. } = head;
            return Err(Delay::OtherDocument { document, name });
        }
        let last = head.seen.values().copied().max().unwrap_or_default();
        if last > self.latest_allowed() {
            return Err(Delay::Clock(last));
        }
        Ok((head, groups))
    }

    /// Why a computer is behind, if it is.
    fn delay(&self, computer: &Computer, files: &Files) -> Option<Delay> {
        let last = self.read.get(computer).map_or(0, |it| it.0);
        let mut after = files.range(last + 1..);
        if last > 0 && after.clone().next().is_none() || self.next(computer, files).is_some() {
            return None;
        }
        let refused = after.find_map(|(number, it)| self.refused(computer, *number, it));
        Some(refused.cloned().unwrap_or(Delay::Waiting))
    }

    fn computers(&self, others: &BTreeMap<Computer, Files>) -> Vec<Linked> {
        let linked = others.iter().map(|(computer, files)| {
            let delay = self.delay(computer, files);
            let name = match &delay {
                Some(Delay::OtherDocument { name, .. }) => Some(name),
                _ => self.read.get(computer).map(|it| &it.1),
            };
            Linked {
                id: computer.clone(),
                name: name.cloned().unwrap_or_default(),
                last: self.seen.get(computer).copied(),
                delay,
            }
        });
        linked.collect()
    }

    /// Whether the folder is of another document.
    fn is_lost(&self, has_own: bool) -> bool {
        let own = &self.link.document;
        let mut votes = BTreeMap::from([(own.clone(), usize::from(has_own))]);
        for Linked { id, delay, .. } in &self.computers {
            let document = match delay {
                Some(Delay::OtherDocument { document, .. }) => document,
                Some(_) if !self.read.contains_key(id) => continue,
                _ => own,
            };
            *votes.entry(document.clone()).or_default() += 1;
        }
        votes.retain(|_, count| *count > 0);
        elected(votes).is_some_and(|document| document != *own)
    }

    fn report(&mut self) {
        let now = Status {
            folder: self.link.folder.clone().unwrap_or_default(),
            checked: self.checked,
            trouble: self.trouble.clone(),
            sending: !matches!(self.sending, Sending::Nothing),
            arrived: !matches!(self.handed, Handed::Nothing),
            computers: self.computers.clone(),
            local_last: self.seen.get(&self.link.computer).copied(),
            waiting: self.waiting.clone(),
            rejected: self.rejected.clone(),
        };
        // Someone else tells how things are once this has stopped.
        if self.told.as_ref() != Some(&now) && self.writes.hold().is_some() {
            (self.tell)(&now);
            self.told = Some(now);
        }
    }

    /// Before closing: only sends, because nobody can take in anything any more.
    pub fn finish(&mut self) {
        if matches!(self.sending, Sending::Nothing) || self.trouble.is_some() {
            return;
        }
        let mut send = || {
            self.load()?;
            let Some(folder) = self.link.folder.clone().filter(|it| it.is_dir()) else {
                return Ok(());
            };
            let own = list(&folder)?.remove(&self.link.computer);
            self.send(&folder, &own.unwrap_or_default())
        };
        // The next opening tries again.
        send().ok();
    }

    /// Sends what is new, unless its folder shows that another copy of the document writes there
    /// too: then this becomes another computer first.
    fn send(&mut self, folder: &Path, own: &Files) -> Result<(), Error> {
        if matches!(self.handed, Handed::NewComputer) {
            return Ok(());
        }
        if !self.is_own(own)? {
            if matches!(self.handed, Handed::Nothing) {
                let after = self.surely_sent(own)?;
                self.hand(Handed::NewComputer, Arrival::NewComputer { after });
            }
            return Ok(());
        }
        let last_full = own.iter().rfind(|it| it.1.full).map_or(0, |it| *it.0);
        let size = |entry: &Entry| stamp(&entry.path).map_or(0, |it| it.0);
        let after = own.range(last_full + 1..);
        let new: u64 = after.clone().map(|it| size(it.1)).sum();
        let worth = own.get(&last_full).map_or(0, size).max(WORTH_FULL);
        let full = self.all || last_full == 0 || new > worth || after.count() >= MOST_FILES;

        let mark = new_id()?;
        let mut head = Head {
            document: self.link.document.clone(),
            computer: self.link.computer.clone(),
            name: self.name.clone(),
            number: self.link.number + 1,
            mark: mark.to_string(),
            full,
            seen: Seen::new(),
        };
        let after = self.link.sent;
        let number = head.number;
        let text = self.on_disk(move |db| {
            head.seen = database::seen(db)?;
            let sent = if full {
                head.seen.values().max().copied()
            } else {
                head.seen.retain(|it, _| *it == head.computer);
                head.seen.values().find(|time| **time > after).copied()
            };
            if !full && sent.is_none() {
                return Ok(None);
            }
            let text = file::write(db, &head, after)?;
            // Before the file: if this stops in between, it is known as its own.
            db.execute("UPDATE link SET next = ?1", [&head.mark])?;
            Ok(Some((text, sent.unwrap_or_default())))
        })?;
        let Some((text, sent)) = text else {
            self.sending = Sending::Nothing;
            return Ok(());
        };
        write(&folder.join(&*self.link.computer), number, full, &text)?;
        self.link = self.on_disk(move |db| {
            db.execute(
                "UPDATE link SET number = ?1, mark = ?2, next = '',
                    before = sent, sent = ?3",
                params![number, mark, sent],
            )?;
            link(db)
        })?;
        (self.sending, self.all) = (Sending::Nothing, false);
        // Those before the last full one, now that there is one after it.
        for (_, entry) in own.range(..last_full) {
            fs::remove_file(&entry.path)?;
        }
        Ok(())
    }

    /// Up to when the others can have what this computer wrote. Another copy can have put its file in
    /// place of the last one: that of before was still there when the last was written.
    fn surely_sent(&self, own: &Files) -> io::Result<i64> {
        let link = &self.link;
        let is_replaced = match own.get(&link.number) {
            Some(entry) => mark(entry)?.as_ref() != Some(&link.mark),
            // Taken away, by a copy that went on, or with those after it.
            None => own.range(link.number..).next().is_some(),
        };
        Ok(if is_replaced { link.before } else { link.sent })
    }

    /// Whether its folder has what this document last wrote there, or was about to write.
    fn is_own(&mut self, own: &Files) -> Result<bool, Error> {
        let Some((number, entry)) = own.last_key_value() else {
            return Ok(self.link.number == 0);
        };
        let mark = mark(entry)?;
        if mark.as_ref() == Some(&self.link.mark) && *number == self.link.number {
            return Ok(true);
        }
        if mark.as_ref() != Some(&self.link.next) || *number != self.link.number + 1 {
            return Ok(false);
        }
        // It stopped before remembering it. What is in it goes again with the next one.
        let number = *number;
        self.link = self.on_disk(move |db| {
            let sql = "UPDATE link SET number = ?1, mark = next, next = ''";
            db.execute(sql, [number])?;
            link(db)
        })?;
        Ok(true)
    }
}

/// `None` if it isn't one of ours.
fn mark(entry: &Entry) -> io::Result<Option<String>> {
    let text = fs::read(&entry.path)?;
    let head = file::read_head(&String::from_utf8_lossy(&text))
        .ok()
        .map(|it| it.0.mark);
    Ok(head)
}

fn delay(error: Unreadable, file: i64) -> Delay {
    match error {
        Unreadable::Partial => Delay::Waiting,
        Unreadable::Newer => Delay::NewerNesso,
        Unreadable::Damaged(reason) => Delay::Damaged { file, reason },
    }
}

/// What the others see this computer as.
pub fn computer_name() -> String {
    let (program, argument) = if cfg!(target_os = "macos") {
        ("scutil", "--get=ComputerName")
    } else {
        ("uname", "-n")
    };
    let arguments = argument.split('=');
    let output = Command::new(program).args(arguments).output();
    let name = output.map(|it| String::from_utf8_lossy(&it.stdout).trim().to_owned());
    let name = name.ok().filter(|name| file::is_name(name));
    name.unwrap_or_else(|| "?".into())
}
