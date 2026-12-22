//! The thread that writes to disk, in order, what has already changed in memory.

use super::{
    backup::{Owned, back_up, day},
    database::{self, Change},
};
use crate::Error;
use rusqlite::Connection;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender},
    },
};

pub enum Message {
    Write(Vec<Change>),
    /// Tries again what failed.
    Retry,
    /// Tries to write everything, then says whether it did.
    Finish(Sender<Result<(), Error>>),
    #[cfg(test)]
    Do(Box<dyn FnOnce(&Connection) + Send>),
}

/// What isn't going well with saving. Everything else goes on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    /// Why the last changes aren't on disk. They are kept in memory and tried again at the next
    /// change.
    pub save: Option<Error>,
    /// Why today's backup is missing. It is tried again at the next opening or the next day.
    pub backup: Option<Error>,
}

pub struct Writer {
    pub db: Connection,
    pub owned: Owned,
    pub folder: PathBuf,
    pub clock: Box<dyn Fn() -> i64 + Send>,
    pub problems: Arc<Mutex<Problems>>,
    pub on_problems: Box<dyn Fn(&Problems) + Send>,
}

impl Writer {
    /// Runs until the sender is dropped.
    pub fn run(mut self, inbox: Receiver<Message>) {
        let mut waiting = Vec::new();
        // A backup is tried once a day: with a full disk, trying at every change would slow down
        // everything.
        let mut backup_day = self.back_up();
        while let Ok(message) = inbox.recv() {
            #[cfg(test)]
            let message = match message {
                Message::Do(run) => {
                    run(&self.db);
                    continue;
                }
                message => message,
            };
            let mut retry = false;
            let mut finish = None;
            for message in std::iter::once(message).chain(inbox.try_iter()) {
                match message {
                    Message::Write(changes) => waiting.extend(changes),
                    Message::Retry => retry = true,
                    Message::Finish(answer) => finish = Some(answer),
                    #[cfg(test)]
                    Message::Do(run) => run(&self.db),
                }
            }
            let mut saved = Ok(());
            let changed = !waiting.is_empty();
            if changed {
                saved = database::write(&mut self.db, &waiting);
                if saved.is_ok() {
                    waiting.clear();
                }
                let error = saved.clone().err();
                self.report(|problems| problems.save = error);
            }
            if let Some(answer) = finish {
                // Nobody is left to tell if the caller has stopped waiting.
                answer.send(saved.clone()).ok();
            }
            let due = changed && day((self.clock)()) != backup_day;
            let failed = || self.problems.lock().expect(LOCK).backup.is_some();
            if saved.is_ok() && (due || retry && failed()) {
                backup_day = self.back_up();
            }
        }
        // An error leaves the `-wal` in place, and the next opening reads it.
        self.db.close().ok();
        drop(self.owned);
    }

    /// Returns the day it was tried.
    fn back_up(&self) -> i64 {
        let now = (self.clock)();
        let error = back_up(&self.db, &self.folder, now).err();
        self.report(|problems| problems.backup = error);
        day(now)
    }

    fn report(&self, change: impl FnOnce(&mut Problems)) {
        let mut problems = self.problems.lock().expect(LOCK);
        let before = problems.clone();
        change(&mut problems);
        let after = problems.clone();
        // The caller can ask for the problems while it is told about them.
        drop(problems);
        if after != before {
            (self.on_problems)(&after);
        }
    }
}

pub const LOCK: &str = "nothing panics while holding this lock";
