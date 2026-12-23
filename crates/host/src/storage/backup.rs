//! Daily backups, and restoring one.

use super::database;
use crate::{
    Error, ErrorCode,
    error::{disk, in_use},
};
use nesso_core::Document;
use rusqlite::{Connection, OpenFlags};
use std::{
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
};

/// How many backups are kept.
const KEPT: usize = 7;
const DAY: i64 = 86_400_000;

/// Dates are in milliseconds since 1970 UTC, like the core's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub path: PathBuf,
    pub date: i64,
}

pub fn database_path(folder: &Path) -> PathBuf {
    folder.join("nesso.db")
}

/// The lock that gives the document in a folder one owner. It is on the folder because restoring
/// replaces the document, and SQLite's lock with it.
pub struct Owned(pub File);

impl Drop for Owned {
    /// Closing the file isn't enough: a process that is just being started shares it for a moment.
    fn drop(&mut self) {
        self.0.unlock().ok();
    }
}

pub fn own(folder: &Path) -> Result<Owned, Error> {
    let owned = File::open(folder)?;
    match owned.try_lock() {
        Ok(()) => Ok(Owned(owned)),
        Err(TryLockError::WouldBlock) => Err(in_use()),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn backup_folder(folder: &Path) -> PathBuf {
    folder.join("backups")
}

/// The day of a date. It is the UTC one, which needs no time zones.
pub fn day(date: i64) -> i64 {
    date.div_euclid(DAY)
}

/// The backups of the document in this folder, latest first.
pub fn backups(folder: &Path) -> Result<Vec<Backup>, Error> {
    let entries = match fs::read_dir(backup_folder(folder)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut backups = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let name = path.file_name().and_then(|name| name.to_str());
        let stamp = name.and_then(|name| name.strip_prefix("nesso-")?.strip_suffix(".db"));
        if let Some(stamp) = stamp
            && let Some(date) = parse_stamp(stamp)?
        {
            backups.push(Backup { path, date });
        }
    }
    backups.sort_by_key(|backup| -backup.date);
    Ok(backups)
}

/// Makes the day's backup, if there isn't one and something changed since the latest, and then
/// deletes the oldest.
pub fn back_up(db: &Connection, folder: &Path, now: i64) -> Result<(), Error> {
    let existing = backups(folder)?;
    if !existing.iter().any(|backup| day(backup.date) == day(now)) {
        let part = clear_part(folder)?;
        let target = part.to_str().ok_or_else(|| {
            let message = "The path of the data folder isn't valid Unicode; rename it";
            Error::new(ErrorCode::Disk, message)
        })?;
        db.execute("VACUUM INTO ?1", [target]).map_err(disk)?;
        let copy = check(&part)?;
        // Not the bytes, which also differ after an undo or a restore. A latest backup that can't
        // be read doesn't count.
        let same =
            |latest: &Backup| check(&latest.path).is_ok_and(|latest| latest.same_data(&copy));
        if existing.first().is_some_and(same) {
            fs::remove_file(&part)?;
        } else {
            sync(&part)?;
            let name = format!("nesso-{}.db", stamp(now)?);
            fs::rename(&part, backup_folder(folder).join(name))?;
        }
    }
    // Also without a new backup: the last try may have stopped here. It must be on disk under its
    // name before an older one goes.
    sync(&backup_folder(folder))?;
    for old in backups(folder)?.iter().skip(KEPT) {
        fs::remove_file(&old.path)?;
    }
    Ok(())
}

/// What can replace a document that doesn't open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub folder: PathBuf,
    /// The latest that can be read.
    pub backup: Option<Backup>,
}

/// `None` if the document may be fine, and what stops it is something else. It reads whole backups,
/// so it takes as long as opening the document.
pub fn recovery(folder: &Path, error: &Error) -> Result<Option<Recovery>, Error> {
    if !replaceable(error) {
        return Ok(None);
    }
    let mut backups = backups(folder)?.into_iter();
    Ok(Some(Recovery {
        folder: folder.into(),
        backup: backups.find(|backup| check(&backup.path).is_ok()),
    }))
}

fn replaceable(error: &Error) -> bool {
    matches!(error.code, ErrorCode::Damaged | ErrorCode::Missing)
}

/// `None` if the document opens: another Nesso may have replaced it since this one tried.
fn own_unreadable(folder: &Path) -> Result<Option<Owned>, Error> {
    let owned = own(folder)?;
    match super::open_owned(folder) {
        Ok(_) => Ok(None),
        Err(error) if replaceable(&error) => Ok(Some(owned)),
        Err(error) => Err(error),
    }
}

/// Puts a backup in place of a document that doesn't open, which is set aside. Does nothing if it
/// opens. Fails without changing anything if the document is in use or the backup isn't valid.
pub fn restore(folder: &Path, backup: &Path, now: i64) -> Result<(), Error> {
    let Some(_owned) = own_unreadable(folder)? else {
        return Ok(());
    };
    let part = clear_part(folder)?;
    // Not `fs::copy`, which would also make the document read-only if the backup is.
    io::copy(&mut File::open(backup)?, &mut File::create(&part)?)?;
    check(&part).map_err(|error| {
        let message = format!("This backup can't be used, choose another. {error}");
        Error::new(error.code, message)
    })?;
    sync(&part)?;
    set_aside(folder, now, false)?;
    fs::rename(&part, database_path(folder))?;
    Ok(sync(folder)?)
}

/// Makes room for an empty document, which the next opening creates. Does nothing if the document
/// opens. The backups are set aside too, or those of the new document would replace them one by one.
pub fn start_from_empty(folder: &Path, now: i64) -> Result<(), Error> {
    match own_unreadable(folder)? {
        Some(_owned) => set_aside(folder, now, true),
        None => Ok(()),
    }
}

/// Renames the document and the files that SQLite keeps next to it: a `-wal` left behind would be
/// applied to the next document.
fn set_aside(folder: &Path, now: i64, backups: bool) -> Result<(), Error> {
    for (from, to) in moves(folder, now, backups)? {
        fs::rename(from, to)?;
    }
    Ok(sync(folder)?)
}

/// What to rename, of what is there. The database first: if this stops halfway, the document is
/// missing instead of half there. The backups last, so that until then they can be restored.
pub fn moves(folder: &Path, now: i64, backups: bool) -> Result<Vec<(PathBuf, PathBuf)>, Error> {
    let aside = format!("nesso-unreadable-{}", stamp(now)?);
    let files = ["", "-wal", "-shm", "-journal"]
        .map(|suffix| (format!("nesso.db{suffix}"), format!("{aside}.db{suffix}")));
    let backups = backups.then(|| ("backups".into(), format!("{aside}-backups")));
    let mut moves = Vec::new();
    for (from, to) in files.into_iter().chain(backups) {
        let (from, to) = (folder.join(from), folder.join(to));
        if to.try_exists()? {
            let message = format!("{} already exists; try again in a second", to.display());
            return Err(Error::new(ErrorCode::Disk, message));
        }
        if from.try_exists()? {
            moves.push((from, to));
        }
    }
    Ok(moves)
}

/// Where a copy is made before it gets its name. Clears what a crash may have left there: SQLite
/// would apply an old journal to the new copy.
fn clear_part(folder: &Path) -> Result<PathBuf, Error> {
    let part = backup_folder(folder).join("nesso.part");
    fs::create_dir_all(backup_folder(folder))?;
    for path in [&part, &part.with_extension("part-journal")] {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(part)
}

/// Reads a copy as a document, which also checks it.
fn check(copy: &Path) -> Result<Document, Error> {
    database::read(&database::connect(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?)
}

/// Waits until a file, or the names in a folder, are on disk; on macOS with `F_FULLFSYNC`.
fn sync(path: &Path) -> io::Result<()> {
    File::open(path)?.sync_all()
}

/// A date for a file name, such as `2026-12-22T091500Z`.
fn stamp(date: i64) -> Result<String, Error> {
    let sql = "SELECT strftime('%Y-%m-%dT%H%M%SZ', ?1 / 1000, 'unixepoch')";
    Ok(Connection::open_in_memory()?.query_row(sql, [date], |row| row.get(0))?)
}

/// `None` if the text isn't a stamp.
fn parse_stamp(text: &str) -> Result<Option<i64>, Error> {
    // SQLite wants colons in the time.
    let sql = "SELECT 1000 * unixepoch(
        substr(?1, 1, 13) || ':' || substr(?1, 14, 2) || ':' || substr(?1, 16))";
    let date: Option<i64> =
        Connection::open_in_memory()?.query_row(sql, [text], |row| row.get(0))?;
    // SQLite also reads other forms, and dates such as February 30.
    Ok(match date {
        Some(date) if stamp(date)? == text => Some(date),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamp_is_a_utc_date() {
        let text = "2000-02-29T123456Z";
        assert_eq!(stamp(951_827_696_789).unwrap(), text);
        assert_eq!(parse_stamp(text).unwrap(), Some(951_827_696_000));
        for text in [
            "2026-02-29T000000Z",
            "2026-12-22",
            "2026-12-22T0915000",
            "è",
        ] {
            assert_eq!(parse_stamp(text).unwrap(), None, "{text}");
        }
    }
}
