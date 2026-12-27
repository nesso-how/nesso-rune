//! Daily backups, and restoring one.

use super::{ALIVE, Message, Storage, database};
use crate::{
    Error, ErrorCode,
    commands::new_id,
    error::{disk, in_use},
    settings,
};
use nesso_core::{
    Author, Document, FieldKind, Fields, Name, Operation, Permissions, Record, Value,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
    sync::{Arc, mpsc::channel},
};

/// Of how many days backups are kept.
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
    #[cfg(unix)]
    let owned = File::open(folder)?;
    #[cfg(windows)]
    let owned = {
        use std::os::windows::fs::OpenOptionsExt;
        // Share reads and writes, but keep the name in place until the lock is released.
        File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0x1 | 0x2)
            .open(folder.join("nesso.lock"))?
    };
    match owned.try_lock() {
        Ok(()) => Ok(Owned(owned)),
        Err(TryLockError::WouldBlock) => Err(in_use()),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

/// Where they go until the person chooses.
fn default_folder(folder: &Path) -> PathBuf {
    folder.join("backups")
}

/// The folder the person chose for the backups, or the default one.
pub fn backup_folder(folder: &Path) -> Result<PathBuf, Error> {
    let place = settings::backups(folder)?;
    let chosen = place.as_deref().and_then(Path::parent);
    Ok(chosen.map_or_else(|| default_folder(folder), Path::to_owned))
}

/// Where the backups of this document are. A chosen folder can have those of other documents, so in
/// it each has a folder of its own, made only when the person chooses: if it isn't there any more,
/// the disk isn't either, and making it would write on another one.
fn place(folder: &Path) -> Result<PathBuf, Error> {
    match settings::backups(folder)? {
        Some(place) if !place.is_dir() => Err(no_folder(place.parent().unwrap_or(&place))),
        Some(place) => Ok(place),
        None => Ok(default_folder(folder)),
    }
}

/// The same, making the default one if it isn't there: a chosen one always is.
fn ready_place(folder: &Path) -> Result<PathBuf, Error> {
    let place = place(folder)?;
    if !place.try_exists()? {
        fs::create_dir(&place)?;
    }
    Ok(place)
}

/// From now on the backups go in this folder. The others stay where they are. Only for who has the
/// document open.
pub fn choose_backup_folder(folder: &Path, chosen: &Path) -> Result<(), Error> {
    let real = chosen.canonicalize()?;
    let is = |path: &Path| path.canonicalize().is_ok_and(|path| path == real);
    let known = settings::backups(folder)?;
    if is(folder) || is(&default_folder(folder)) {
        return remember(folder, Json::Null);
    }
    if known.as_deref().is_some_and(is) {
        return Ok(());
    }
    let name = match known.as_deref().and_then(Path::file_name) {
        Some(name) => name.to_owned(),
        None => format!("nesso-{}", new_id()?).into(),
    };
    let place = chosen.join(name);
    match fs::create_dir(&place) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error.into()),
        _ => sync(chosen)?,
    }
    remember(folder, json!(text(&place)?))
}

/// Whatever is wrong with the other choices.
fn remember(folder: &Path, place: Json) -> Result<(), Error> {
    settings::change(folder, |settings| {
        settings::set(settings, "backups", place);
        Ok(())
    })
}

fn no_folder(chosen: &Path) -> Error {
    Error::because(ErrorCode::NoBackupFolder, chosen.display(), |path| {
        format!(
            "The folder for the backups, {path}, isn't there; connect its disk, or choose another \
             in the settings"
        )
    })
}

/// Whether there are backups, or could be where nobody can look now.
pub fn may_have_some(folder: &Path) -> Result<bool, Error> {
    let elsewhere = backups(folder).map_or(true, |backups| !backups.is_empty());
    Ok(elsewhere || !backups_in(&default_folder(folder))?.is_empty())
}

/// The day of a date. It is the UTC one, which needs no time zones.
pub fn day(date: i64) -> i64 {
    date.div_euclid(DAY)
}

/// The backups of the document in this folder, latest first.
pub fn backups(folder: &Path) -> Result<Vec<Backup>, Error> {
    backups_in(&place(folder)?)
}

fn backups_in(place: &Path) -> Result<Vec<Backup>, Error> {
    let entries = match fs::read_dir(place) {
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
/// deletes those older than the latest seven days that have one. By day, because each restore adds one.
pub fn back_up(db: &Connection, folder: &Path, now: i64) -> Result<(), Error> {
    let place = ready_place(folder)?;
    let existing = backups_in(&place)?;
    if !existing.iter().any(|backup| day(backup.date) == day(now)) {
        add(db, &place, now)?;
    }
    // Also without a new backup: the last try may have stopped here. It must be on disk under its
    // name before an older one goes.
    sync(&place)?;
    let backups = backups_in(&place)?;
    let mut days: Vec<i64> = backups.iter().map(|backup| day(backup.date)).collect();
    days.dedup();
    if let Some(oldest) = days.get(KEPT - 1) {
        for old in backups.iter().filter(|backup| day(backup.date) < *oldest) {
            fs::remove_file(&old.path)?;
        }
    }
    Ok(())
}

/// Adds a backup, unless it would be the same as the latest. None can have this date already.
fn add(db: &Connection, place: &Path, date: i64) -> Result<(), Error> {
    let part = clear_part(place)?;
    let copy = copy(db, &part)?;
    // Not the bytes, which also differ after an undo or a restore. A latest backup that can't be
    // read doesn't count.
    let arrived = waiting(&part)?;
    let same = |latest: &Backup| {
        check(&latest.path).is_ok_and(|latest| latest.same_data(&copy))
            && waiting(&latest.path).is_ok_and(|latest| latest == arrived)
    };
    if backups_in(place)?.first().is_some_and(same) {
        return Ok(fs::remove_file(&part)?);
    }
    let path = place.join(format!("nesso-{}.db", stamp(date)?));
    Ok(fs::rename(&part, path)?)
}

/// Copies the document to a file that isn't there, and waits until it is whole and on disk.
fn copy(db: &Connection, to: &Path) -> Result<Document, Error> {
    #[cfg(unix)]
    database::copy(db, text(to)?)?;
    #[cfg(windows)]
    {
        // VACUUM first copies the local path and computer name. Clear them in the data folder,
        // before writing anything to the folder the person chose.
        let folder = db.path().and_then(|path| Path::new(path).parent());
        let folder = folder.ok_or_else(|| disk("the document has no folder"))?;
        let part = clear_part(folder)?;
        let copied = database::copy(db, text(&part)?).and_then(|()| {
            fs::copy(&part, to)?;
            Ok(())
        });
        fs::remove_file(part).ok();
        copied?;
    }
    let copy = check(to)?;
    sync(to)?;
    Ok(copy)
}

/// Copies the document to a file anywhere, but never over one of Nesso's own.
pub fn save_copy(db: &Connection, folder: &Path, to: &Path) -> Result<(), Error> {
    let (Some(parent), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(disk("this isn't the path of a file"));
    };
    let parent = parent.canonicalize()?;
    // Where the backups are can be unknown, but then nothing can be written there either.
    let own = [Some(folder.to_owned()), place(folder).ok()];
    let mut own = own
        .iter()
        .flatten()
        .filter_map(|own| own.canonicalize().ok());
    if own.any(|own| parent.starts_with(own)) {
        let message = "Nesso keeps its own files in this folder; choose another for the copy";
        return Err(Error::new(ErrorCode::OwnFile, message));
    }
    let part = parent.join(format!(".nesso-{}.part", new_id()?));
    let copied = copy(db, &part).and_then(|_| Ok(fs::rename(&part, parent.join(name))?));
    if copied.is_err() {
        fs::remove_file(&part).ok();
        fs::remove_file(part.with_extension("part-journal")).ok();
    }
    copied?;
    Ok(sync(&parent)?)
}

/// What can replace a document that doesn't open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub folder: PathBuf,
    /// The latest that can be read.
    pub backup: Option<Backup>,
    /// Why those in the chosen folder can't be seen.
    pub unseen: Option<Error>,
}

/// `None` if the document may be fine, and what stops it is something else. It reads whole backups,
/// so it takes as long as opening the document.
pub fn recovery(folder: &Path, error: &Error) -> Result<Option<Recovery>, Error> {
    if !replaceable(error) {
        return Ok(None);
    }
    // Also those from before the person chose another folder.
    let mut all = backups_in(&default_folder(folder))?;
    let chosen = backups(folder);
    let unseen = chosen.as_ref().err().cloned();
    all.extend(chosen.unwrap_or_default());
    all.sort_by_key(|backup| -backup.date);
    Ok(Some(Recovery {
        folder: folder.into(),
        backup: all.into_iter().find(|it| check(&it.path).is_ok()),
        unseen,
    }))
}

fn replaceable(error: &Error) -> bool {
    use ErrorCode::{Damaged, Missing, OlderFormat};
    matches!(error.code, Damaged | Missing | OlderFormat)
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
    let part = bring(folder, backup)?;
    set_aside(folder, now, false)?;
    fs::rename(&part, database_path(folder))?;
    Ok(sync(folder)?)
}

/// Copies a backup next to the document, whose disk can be another one, and checks it.
fn bring(folder: &Path, backup: &Path) -> Result<PathBuf, Error> {
    let part = clear_part(folder)?;
    // Not `fs::copy`, which would also make the document read-only if the backup is.
    io::copy(&mut File::open(backup)?, &mut File::create(&part)?)?;
    check(&part).map_err(unusable)?;
    sync(&part)?;
    Ok(part)
}

fn unusable(error: Error) -> Error {
    let reason = error.reason.unwrap_or(error.message);
    Error::because(ErrorCode::UnusableBackup, reason, |reason| {
        format!("This backup can't be used ({reason}); choose another")
    })
}

/// Backs up the document as it is before going back to a backup, unless the latest is the same.
pub fn keep(db: &Connection, folder: &Path, now: i64) -> Result<(), Error> {
    let place = ready_place(folder)?;
    // The latest, also if the clock was once ahead, or it would be the first to be deleted.
    let latest = backups_in(&place)?.first().map(|latest| latest.date);
    let date = latest.map_or(now, |latest| now.max(latest + 1_000));
    // Without deleting the oldest, which can be the one to go back to.
    add(db, &place, date)?;
    Ok(sync(&place)?)
}

impl Storage {
    /// Makes the document as it was in a backup, with one change like any other, after a backup of
    /// the document as it is now. If any step fails no record changes: at most the declarations
    /// that only the backup has stay, which harms nothing.
    ///
    /// Returns the types whose records it doesn't change itself, because they have been declared
    /// anew since the backup, or need some that have. What it deletes still takes with it those that
    /// need it, and clears the references to it.
    ///
    /// It reads and compares two whole documents, so never use it on the UI thread.
    pub fn go_back(&mut self, backup: &Path) -> Result<BTreeSet<Name>, Error> {
        self.finish_arriving();
        let backup = check(backup).map_err(unusable)?;
        let now = self.document();
        let differs =
            |(name, declared): &(&Name, _)| now.record_type(name).is_ok_and(|now| now != *declared);
        let differ = backup.types().filter(differs);
        let mut stay: BTreeSet<_> = differ.map(|(name, _)| name.clone()).collect();
        // What needs a record that can't come back can't either.
        while let Some((name, _)) = backup.types().find(|(name, declared)| {
            let mut fields = declared.fields.values();
            !stay.contains(*name)
                && has(&backup, name)
                && fields.any(|field| {
                    field.required && matches!(&field.kind, FieldKind::Ref(to) if stay.contains(to))
                })
        }) {
            stay.insert(name.clone());
        }

        let comes = all(&backup).filter(|record| !stay.contains(&record.type_name));
        let comes: Vec<_> = comes.collect();
        // An id is for ever of the type that had it first, also once deleted.
        for Record { id, type_name, .. } in comes.iter().map(|record| &**record) {
            let known = now.marked().get(id).map(|known| &known.type_name);
            if let Some(known) = known.filter(|known| *known != type_name) {
                let reason =
                    format!("in this document the id of its {type_name} {id} belongs to a {known}");
                return Err(unusable(Error::new(ErrorCode::UnusableBackup, reason)));
            }
        }

        let (answer, kept) = channel();
        self.send(Message::Keep(answer));
        kept.recv().expect(ALIVE)?;
        for (name, declared) in backup.types() {
            if self.document().record_type(name).is_err() {
                self.declare(name.clone(), declared.clone())?;
            }
        }

        let now = self.document();
        let back = comes.iter().filter_map(|record| {
            let mut fields = record.fields.clone();
            // To one that stays as it is, if it is there.
            fields.retain(|_, value| match value {
                Value::Ref(id) => backup
                    .get(id)
                    .is_some_and(|it| !stay.contains(&it.type_name) || is_there(now, it)),
                _ => true,
            });
            back(now.get(&record.id), record, fields)
        });
        // What goes is last, when nothing that comes back points to it any more. It takes with it
        // what needs it, also of the types that stay.
        let gone = all(now)
            .filter(|record| !stay.contains(&record.type_name) && !is_there(&backup, record));
        let gone = gone.map(|record| Operation::Delete {
            id: record.id.clone(),
        });
        let batch = back.chain(gone).collect();
        stay.retain(|name| has(&backup, name) || has(now, name));
        self.change(
            Author::Person,
            "backup.restore".into(),
            None,
            |mut change| {
                let result = change.apply(batch, &Permissions::All);
                (change, result)
            },
        )?;
        Ok(stay)
    }
}

fn all(document: &Document) -> impl Iterator<Item = Arc<Record>> {
    let of_type = |name| document.list(name, &Fields::new()).unwrap_or_default();
    document.types().flat_map(move |(name, _)| of_type(name))
}

pub fn has(document: &Document, type_name: &str) -> bool {
    let records = document.list(type_name, &Fields::new());
    records.is_ok_and(|records| !records.is_empty())
}

/// With the same type: another can have its id.
fn is_there(document: &Document, record: &Record) -> bool {
    let found = document.get(&record.id);
    found.is_some_and(|found| found.type_name == record.type_name)
}

/// What gives a record these fields, if it doesn't have them.
fn back(now: Option<&Arc<Record>>, record: &Record, fields: Fields) -> Option<Operation> {
    let id = record.id.clone();
    let Some(now) = now else {
        return Some(Operation::Create {
            type_name: record.type_name.clone(),
            id: Some(id),
            fields,
        });
    };
    let names = now.fields.keys().chain(fields.keys());
    let differ = names.filter(|name| now.fields.get(*name) != fields.get(*name));
    let differ = differ.map(|name| (name.clone(), fields.get(name).cloned()));
    let fields: BTreeMap<_, _> = differ.collect();
    (!fields.is_empty()).then_some(Operation::Update { id, fields })
}

/// Makes room for an empty document, which the next opening creates. Does nothing if the document
/// opens. The backups are set aside too, or those of the new document would replace them one by one.
/// In a chosen folder they stay, and the new document gets another place in it, or the default one
/// if the disk isn't there.
pub fn start_from_empty(folder: &Path, now: i64) -> Result<(), Error> {
    match own_unreadable(folder)? {
        Some(_owned) => {
            // First, because it can fail.
            let old = settings::backups(folder)?;
            set_aside(folder, now, true)?;
            if let Some(old) = old {
                remember(folder, Json::Null)?;
                if let Some(chosen) = old.parent().filter(|_| old.is_dir()) {
                    choose_backup_folder(folder, chosen).ok();
                }
            }
            Ok(())
        }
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
    let part = folder.join("nesso.part");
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

/// What arrived from other computers and isn't in the document yet.
fn waiting(copy: &Path) -> Result<Vec<String>, Error> {
    let db = database::connect(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let sql = "SELECT json_array(type, version, fields, key, id, record) FROM waiting ORDER BY 1";
    let mut query = db.prepare(sql)?;
    let rows = query.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// SQLite and `settings.json` take a path only as text.
pub fn text(path: &Path) -> Result<&str, Error> {
    path.to_str().ok_or_else(|| {
        let message = format!("{} isn't valid Unicode; rename it", path.display());
        Error::new(ErrorCode::Disk, message)
    })
}

/// Waits until a file, or the names in a folder, are on disk; on macOS with `F_FULLFSYNC`.
pub fn sync(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        if fs::metadata(path)?.is_dir() {
            return Ok(());
        }
        File::options().write(true).open(path)?.sync_all()
    }
    #[cfg(unix)]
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
