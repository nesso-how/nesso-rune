//! The document on disk: read once into memory, then written in the background.

mod backup;
mod database;
pub(crate) mod json;
mod writer;

pub use backup::{Backup, backups, restore};
pub use writer::Problems;

use crate::{Error, ErrorCode};
use database::Change;
use nesso_core::{Author, Batch, Document, Name, Permissions, RecordType, Step, Transaction};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Sender, channel},
    },
    thread::{self, JoinHandle},
};
use writer::{LOCK, Message, Writer};

/// Where the document is, unless `NESSO_DATA` names another folder.
pub fn data_folder() -> Result<PathBuf, Error> {
    if let Some(folder) = env::var_os("NESSO_DATA").filter(|folder| !folder.is_empty()) {
        return Ok(folder.into());
    }
    let home = env::home_dir().ok_or_else(|| {
        let message = "There is no home folder to keep the document in; set NESSO_DATA to a folder";
        Error::new(ErrorCode::Disk, message)
    })?;
    let data = if cfg!(target_os = "macos") {
        "Library/Application Support"
    } else {
        ".local/share"
    };
    // The current Nesso already uses `nesso`.
    Ok(home.join(data).join("nesso-rune"))
}

/// An open document, which nobody else can open. Changes are made in memory first, so only
/// opening and closing wait for the disk.
///
/// End with [`close`](Self::close). Dropping it writes the last changes without waiting for them,
/// and loses the ones that already failed.
pub struct Storage {
    document: Document,
    queue: Sender<Message>,
    problems: Arc<Mutex<Problems>>,
    thread: JoinHandle<()>,
}

impl Storage {
    /// Opens the document in this folder, or creates it. If it doesn't open, nothing on disk
    /// changes.
    ///
    /// `clock` gives the time in milliseconds since 1970 UTC, for the daily backup. `on_problems`
    /// is called when [`problems`](Self::problems) change, from the thread that writes.
    pub fn open(
        folder: &Path,
        clock: impl Fn() -> i64 + Send + 'static,
        on_problems: impl Fn(&Problems) + Send + 'static,
    ) -> Result<Self, Error> {
        fs::create_dir_all(folder)?;
        let owned = backup::own(folder)?;
        let path = backup::database_path(folder);
        let empty = match fs::metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => true,
            metadata => metadata?.len() == 0,
        };
        // SQLite would delete a `-wal` without its database.
        if empty && (path.with_extension("db-wal").try_exists()? || !backups(folder)?.is_empty()) {
            return Err(Error::new(
                ErrorCode::Missing,
                "The document is missing from its folder; put it back, or restore a backup",
            ));
        }
        let (db, document) = database::open(&path)?;
        let problems = Arc::<Mutex<Problems>>::default();
        let writer = Writer {
            db,
            owned,
            folder: folder.into(),
            clock: Box::new(clock),
            problems: problems.clone(),
            on_problems: Box::new(on_problems),
        };
        let (queue, inbox) = channel();
        let thread = thread::Builder::new()
            .name("storage".into())
            .spawn(move || writer.run(inbox))?;
        Ok(Self {
            document,
            queue,
            problems,
            thread,
        })
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn apply(
        &mut self,
        batch: Batch,
        permissions: &Permissions,
    ) -> Result<(), nesso_core::Error> {
        let changes = ids(self.document.apply(batch, permissions)?);
        self.write(changes);
        Ok(())
    }

    /// Makes several changes as one undo step, written once they are complete, or none of them.
    pub(crate) fn change<T, E>(
        &mut self,
        author: Author,
        command: Name,
        change: impl FnOnce(Transaction) -> (Transaction, Result<T, E>),
    ) -> Result<T, E> {
        let (value, step) = self.document.transaction(author, command, change)?;
        let changes = ids(step);
        self.write(changes);
        Ok(value)
    }

    /// From outside it is a command, which checks the author, like redo.
    pub(crate) fn undo(&mut self) {
        let changes = ids(self.document.undo());
        self.write(changes);
    }

    pub(crate) fn redo(&mut self) {
        let changes = ids(self.document.redo());
        self.write(changes);
    }

    pub fn declare(&mut self, name: Name, declared: RecordType) -> Result<(), nesso_core::Error> {
        let known = self.document.record_type(&name).ok() == Some(&declared);
        self.document.declare(name.clone(), declared.clone())?;
        if !known {
            self.send(Message::Write([Change::Declare(name, declared)].into()));
        }
        Ok(())
    }

    pub fn problems(&self) -> Problems {
        self.problems.lock().expect(LOCK).clone()
    }

    /// Tries again to save and to back up, if that failed, without waiting for the next change.
    pub fn retry(&self) {
        self.send(Message::Retry);
    }

    /// Writes what is waiting, and closes. If it can't, it gives the document back still open, with
    /// the reason: dropping it then loses the changes that aren't on disk.
    pub fn close(self) -> Result<(), (Box<Self>, Error)> {
        let (answer, saved) = channel();
        self.send(Message::Finish(answer));
        if let Err(error) = saved.recv().expect(ALIVE) {
            return Err((Box::new(self), error));
        }
        drop(self.queue);
        self.thread.join().expect(ALIVE);
        Ok(())
    }

    /// Hands over the records with these ids as they are now.
    fn write(&self, ids: Vec<nesso_core::Id>) {
        let change = |id: nesso_core::Id| match self.document.get(&id) {
            Some(record) => Change::Put(record.clone()),
            None => Change::Delete(id),
        };
        let changes: Vec<_> = ids.into_iter().map(change).collect();
        if !changes.is_empty() {
            self.send(Message::Write(changes));
        }
    }

    fn send(&self, message: Message) {
        // Better to stop than to go on without saving.
        self.queue.send(message).expect(ALIVE);
    }
}

const ALIVE: &str = "the thread that writes runs as long as the storage";

fn ids(step: Option<&Step>) -> Vec<nesso_core::Id> {
    step.into_iter().flat_map(Step::ids).cloned().collect()
}

#[cfg(test)]
mod properties;
#[cfg(test)]
pub(crate) mod tests;
