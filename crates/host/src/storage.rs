//! The document on disk: read once into memory, then written in the background.

mod backup;
mod database;
#[cfg(windows)]
mod default_windows;
pub(crate) mod json;
mod sync;
mod writer;

pub use backup::{Backup, Recovery, backup_folder, backups, recovery, restore, start_from_empty};
pub use sync::{Choice, Delay, Linked, Status, Trouble};
pub use writer::Problems;

use crate::{Error, ErrorCode};
use database::Change;
use nesso_core::{Author, Document, Name, RecordType, Transaction, Visit};
use rusqlite::Connection;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use sync::{Running, Tell};
use writer::{Clock, Message, Writer};

/// Where the document is, unless `NESSO_DATA` names another folder. A debug build has only that
/// one, so work on the app never opens a real document by mistake.
pub fn data_folder() -> Result<PathBuf, Error> {
    if let Some(folder) = chosen_folder() {
        return Ok(folder);
    }
    #[cfg(all(windows, debug_assertions))]
    if let Some(profile) = env::var_os("USERPROFILE").map(PathBuf::from)
        && env::var_os("NESSO_TEST_UPDATE_PORT").is_some()
        && let Ok(temp_profile) = env::temp_dir().join("nesso-install-smoke").canonicalize()
        && profile
            .canonicalize()
            .is_ok_and(|path| path == temp_profile)
    {
        return default_windows::open(profile.join("Nesso"));
    }
    #[cfg(windows)]
    return default_windows::open(real_folder("Nesso", "", "USERPROFILE")?);
    // The current Nesso already uses `nesso` on macOS and Linux.
    #[cfg(not(windows))]
    real_folder("nesso-rune", ".local/share", "LOCALAPPDATA")
}

/// Where the previous Nesso keeps its settings, unless `NESSO_DATA` names a folder: then it is
/// `previous` in that one, so trying the import never finds real data by itself.
pub fn previous_folder() -> Result<PathBuf, Error> {
    let real = || real_folder("nesso", ".config", "APPDATA");
    chosen_folder().map_or_else(real, |folder| Ok(folder.join("previous")))
}

pub(crate) fn chosen_folder() -> Option<PathBuf> {
    let folder = env::var_os("NESSO_DATA").filter(|folder| !folder.is_empty());
    folder.map(PathBuf::from)
}

/// A folder in the home or the Windows profile.
fn real_folder(name: &str, linux: &str, windows: &str) -> Result<PathBuf, Error> {
    if cfg!(debug_assertions) {
        let message = "A debug build doesn't open the real document; set NESSO_DATA to another folder, or use --scene";
        return Err(Error::new(ErrorCode::Disk, message));
    }
    let no_home = || {
        let message = "There is no home folder to keep the document in; set NESSO_DATA to a folder";
        Error::new(ErrorCode::Disk, message)
    };
    if cfg!(windows) {
        let profile = env::var_os(windows).map(PathBuf::from);
        let profile = profile
            .filter(|path| path.is_absolute())
            .ok_or_else(no_home)?;
        return Ok(profile.join(name));
    }
    let home = env::home_dir().ok_or_else(no_home)?;
    let base = if cfg!(target_os = "macos") {
        "Library/Application Support"
    } else {
        linux
    };
    Ok(home.join(base).join(name))
}

/// An open document, which nobody else can open. Edits change it in memory and enqueue writes.
/// Calls that explicitly persist changes can wait for the disk.
///
/// End with [`close`](Self::close). Dropping it writes the last changes without waiting for them,
/// and loses the ones that already failed.
pub struct Storage {
    /// Shared only while a plugin reads it.
    document: Arc<Document>,
    clock: Clock,
    queue: Sender<Message>,
    thread: JoinHandle<()>,
    changes: u64,
    /// Who follows the shared folder, and what does it now if there is one.
    watcher: Option<Tell>,
    exchange: Option<Running>,
    /// What came back while a change or an action took in the rest of an arrival.
    returned: Vec<(nesso_core::Id, nesso_core::Computer)>,
}

/// Tries again for ten seconds while the document is in use: whoever has it may be opening it,
/// closing it, or running a command. It blocks, so never use it on the UI thread.
pub fn when_free<T>(mut attempt: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    for _ in 0..200 {
        match attempt() {
            Err(error) if error.code == ErrorCode::InUse => {
                thread::sleep(Duration::from_millis(50))
            }
            result => return result,
        }
    }
    attempt()
}

impl Storage {
    /// Opens the document in this folder, or creates it. If it doesn't open, the existing
    /// document is left alone.
    ///
    /// `clock` gives the time in milliseconds since 1970 UTC, for the daily backup and for the marks
    /// of what changes. `on_problems` is called when they change, from the thread that writes.
    pub fn open(
        folder: &Path,
        clock: impl Fn() -> i64 + Send + Sync + 'static,
        on_problems: impl Fn(&Problems) + Send + 'static,
    ) -> Result<Self, Error> {
        fs::create_dir_all(folder)?;
        let owned = backup::own(folder)?;
        let (db, mut document) = open_owned(folder)?;
        let file = database::file_identity(&backup::database_path(folder))?;
        let moved = database::moved(&db, file, &mut document)?;
        let clock: Clock = Arc::new(clock);
        let writer = Writer {
            db,
            owned,
            folder: folder.into(),
            clock: clock.clone(),
            problems: Problems::default(),
            on_problems: Box::new(on_problems),
        };
        let (queue, inbox) = channel();
        let thread = thread::Builder::new()
            .name("storage".into())
            .spawn(move || writer.run(inbox))?;
        let storage = Self {
            document: Arc::new(document),
            clock,
            queue,
            thread,
            changes: 0,
            watcher: None,
            exchange: None,
            returned: Vec::new(),
        };
        if let Some(moved) = moved {
            storage.send(Message::Write([moved].into()));
        }
        Ok(storage)
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// For the functions of a script, which can't borrow it. Release it before the next change.
    pub(crate) fn share(&self) -> Arc<Document> {
        self.document.clone()
    }

    fn document_mut(&mut self) -> &mut Document {
        // A copy could take longer than a frame.
        Arc::get_mut(&mut self.document).expect("who reads the document releases it at once")
    }

    /// Makes several changes as one undo step, written once they are complete, or none of them.
    pub(crate) fn change<T, E>(
        &mut self,
        author: Author,
        command: Name,
        visit: Option<Visit>,
        change: impl FnOnce(Transaction) -> (Transaction, Result<T, E>),
    ) -> Result<T, E> {
        // Not under who is writing, who deletes nothing.
        if visit.is_none() {
            self.finish_arriving();
        }
        let now = (self.clock)();
        let document = self.document_mut();
        let (value, changes) = document.transaction(now, author, command, visit, change)?;
        self.write(changes);
        Ok(value)
    }

    /// From outside it is a command, which checks the author, like redo.
    pub(crate) fn undo(&mut self) -> Result<(), nesso_core::Error> {
        self.finish_arriving();
        let now = (self.clock)();
        let changes = self.document_mut().undo(now)?;
        self.write(changes);
        Ok(())
    }

    pub(crate) fn redo(&mut self) -> Result<(), nesso_core::Error> {
        self.finish_arriving();
        let now = (self.clock)();
        let changes = self.document_mut().redo(now)?;
        self.write(changes);
        Ok(())
    }

    pub(crate) fn declare(
        &mut self,
        name: Name,
        declared: RecordType,
    ) -> Result<(), nesso_core::Error> {
        self.finish_arriving();
        let now = (self.clock)();
        let known = self.document.record_type(&name).ok() == Some(&declared);
        let document = self.document_mut();
        let ids = document.declare(now, name.clone(), declared.clone())?;
        // First, because the new declaration may not allow what they were.
        self.write(ids);
        if !known {
            self.send(Message::Write([Change::Declare(name, declared)].into()));
            self.tell_exchange();
        }
        Ok(())
    }

    /// Tries again to save and to back up, if that failed, without waiting for the next change.
    pub fn retry(&self) {
        self.send(Message::Retry);
    }

    /// From now on the backups go in this folder, which gets today's at once: if that fails, it is
    /// one of the [`Problems`]. Those made until now stay where they are.
    pub fn choose_backup_folder(&self, chosen: PathBuf) -> Receiver<Result<(), Error>> {
        let (answer, done) = channel();
        self.send(Message::ChooseFolder(chosen, answer));
        done
    }

    /// Writes the document as it is now to this file, which it replaces only once the copy is
    /// whole.
    pub fn save_copy(&self, to: PathBuf) -> Receiver<Result<(), Error>> {
        let (answer, saved) = channel();
        self.send(Message::Copy(to, answer));
        saved
    }

    /// Writes what is waiting, and closes. If it can't, it gives the document back still open, with
    /// the reason: dropping it then loses the changes that aren't on disk.
    ///
    /// The last changes also go to the shared folder, if that takes less than two seconds. If not,
    /// the next opening sends them.
    pub fn close(mut self) -> Result<(), (Box<Self>, Error)> {
        self.finish_arriving();
        if let Err(error) = self.saved().recv().expect(ALIVE) {
            return Err((Box::new(self), error));
        }
        if let Some(exchange) = self.exchange.take() {
            exchange.finish(sync::LONGEST_WAIT);
        }
        self.send(Message::Close);
        self.thread.join().expect(ALIVE);
        Ok(())
    }

    /// Says, once all that is waiting has been written, whether it is on disk.
    pub(crate) fn saved(&self) -> Receiver<Result<(), Error>> {
        let (answer, saved) = channel();
        self.send(Message::Save(answer));
        saved
    }

    /// How many times the document changed since it was opened.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Hands over what is kept now of the records with these ids, also deleted.
    fn write(&mut self, ids: Vec<nesso_core::Id>) {
        if !ids.is_empty() {
            self.write_with(ids, Vec::new());
            self.tell_exchange();
        }
    }

    /// The same, with what was seen and something else, all together or not at all.
    fn write_with(&mut self, ids: Vec<nesso_core::Id>, mut changes: Vec<Change>) {
        self.changes += u64::from(!ids.is_empty());
        let document = &self.document;
        let change = |id| {
            Some(Change::Put(
                Arc::clone(&id),
                document.marked().get(&id)?.clone(),
            ))
        };
        changes.extend(ids.into_iter().filter_map(change));
        let seen = document.seen().iter();
        changes.extend(seen.map(|(it, time)| Change::Seen(it.clone(), *time)));
        self.send(Message::Write(changes));
    }

    fn send(&self, message: Message) {
        // Better to stop than to go on without saving.
        self.queue.send(message).expect(ALIVE);
    }
}

/// Opens or creates the document in a folder that the caller owns.
fn open_owned(folder: &Path) -> Result<(Connection, Document), Error> {
    let path = backup::database_path(folder);
    let empty = match fs::metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => true,
        metadata => metadata?.len() == 0,
    };
    // SQLite would delete a `-wal` without its database.
    if empty && (path.with_extension("db-wal").try_exists()? || backup::may_have_some(folder)?) {
        return Err(Error::new(
            ErrorCode::Missing,
            "The document is missing from its folder; put it back, restore a backup, or start from \
             empty",
        ));
    }
    database::open(&path)
}

const ALIVE: &str = "the thread that writes runs as long as the storage";

#[cfg(test)]
mod properties;
#[cfg(test)]
pub(crate) mod tests;
