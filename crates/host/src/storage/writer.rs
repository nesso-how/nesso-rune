//! The thread that writes to disk what has already changed in memory.

use super::{
    backup::{self, Owned, day},
    database::{self, Change},
};
use crate::Error;
use rusqlite::Connection;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, Sender},
    },
};

pub enum Message {
    Write(Vec<Change>),
    /// Tries again what failed.
    Retry,
    /// Tries to write everything, then says whether it did.
    Save(Sender<Result<(), Error>>),
    /// For the backups.
    ChooseFolder(PathBuf, Sender<Result<(), Error>>),
    Copy(PathBuf, Sender<Result<(), Error>>),
    /// Before going back to a backup.
    Keep(Sender<Result<(), Error>>),
    /// Runs this with the result of saving everything that was waiting.
    Do(AfterSave),
    /// Ends, whoever else could still send something.
    Close,
}

type AfterSave = Box<dyn FnOnce(&Connection, Result<(), Error>) + Send>;

/// What isn't going well with saving. Everything else goes on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    /// Why the last changes aren't on disk. They are kept in memory and tried again at the next
    /// change.
    pub save: Option<Error>,
    /// Why today's backup is missing. It is tried again at the next opening or the next day.
    pub backup: Option<Error>,
}

/// The time in milliseconds since 1970 UTC.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct Writer {
    pub db: Connection,
    pub owned: Owned,
    pub folder: PathBuf,
    pub clock: Clock,
    pub problems: Problems,
    pub on_problems: Box<dyn Fn(&Problems) + Send>,
}

impl Writer {
    /// Runs until it is told to close, or nobody can send anything more.
    pub fn run(mut self, inbox: Receiver<Message>) {
        let mut waiting = BTreeMap::new();
        // A backup is tried once a day: with a full disk, trying at every change would slow down
        // everything.
        let mut backup_day = self.back_up();
        let mut closes = false;
        while !closes && let Ok(message) = inbox.recv() {
            let mut retry = false;
            let (mut askers, mut folders, mut copies) = (Vec::new(), Vec::new(), Vec::new());
            let (mut keepers, mut runs) = (Vec::new(), Vec::new());
            for message in std::iter::once(message).chain(inbox.try_iter()) {
                match message {
                    // Only the last of each is needed: a note is written again at every letter,
                    // and with a full disk an earlier one may be too long to ever fit.
                    Message::Write(changes) => {
                        waiting.extend(changes.into_iter().map(|change| (change.key(), change)))
                    }
                    Message::Retry => retry = true,
                    Message::Save(answer) => askers.push(answer),
                    Message::ChooseFolder(to, answer) => folders.push((to, answer)),
                    Message::Copy(to, answer) => copies.push((to, answer)),
                    Message::Keep(answer) => keepers.push(answer),
                    Message::Do(run) => runs.push(run),
                    Message::Close => closes = true,
                }
            }
            let mut saved = Ok(());
            let changed = !waiting.is_empty();
            if changed {
                saved = database::write(&mut self.db, waiting.values());
                if saved.is_ok() {
                    waiting.clear();
                }
                let error = saved.clone().err();
                self.report(|problems| problems.save = error);
            }
            for run in runs {
                run(&self.db, saved.clone());
            }
            for answer in askers {
                // Nobody is left to tell if the caller has stopped waiting.
                answer.send(saved.clone()).ok();
            }
            for (to, answer) in copies {
                let copied = saved.clone();
                let copied = copied.and_then(|()| backup::save_copy(&self.db, &self.folder, &to));
                answer.send(copied).ok();
            }
            for answer in keepers {
                let kept = saved.clone();
                let kept = kept.and_then(|()| backup::keep(&self.db, &self.folder, (self.clock)()));
                answer.send(kept).ok();
            }
            let due = changed && day((self.clock)()) != backup_day;
            if saved.is_ok() && (due || retry && self.problems.backup.is_some()) {
                backup_day = self.back_up();
            }
            for (chosen, answer) in folders {
                let done = backup::choose_backup_folder(&self.folder, &chosen);
                if done.is_ok() {
                    backup_day = self.back_up();
                }
                answer.send(done).ok();
            }
        }
        // An error leaves the `-wal` in place, and the next opening reads it.
        self.db.close().ok();
        drop(self.owned);
    }

    /// Returns the day it was tried.
    fn back_up(&mut self) -> i64 {
        let now = (self.clock)();
        let error = backup::back_up(&self.db, &self.folder, now).err();
        self.report(|problems| problems.backup = error);
        day(now)
    }

    fn report(&mut self, change: impl FnOnce(&mut Problems)) {
        let before = self.problems.clone();
        change(&mut self.problems);
        if self.problems != before {
            (self.on_problems)(&self.problems);
        }
    }
}
