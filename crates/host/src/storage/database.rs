//! The SQLite file: how it is opened, read, and written.
//!
//! On Unix, never open `nesso.db` with `std::fs`: closing that file would drop the lock that SQLite
//! holds on it for the whole process. On Windows those locks belong to SQLite's handle.

use super::json::{self, Columns};
use crate::{
    Error, ErrorCode,
    commands::new_id,
    error::{damaged, disk},
};
use nesso_core::{Computer, Document, Id, Marked, Name, RecordType, Seen};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, config::DbConfig, params};
use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

/// Goes up whenever an older Nesso couldn't read the data, so also when one of Nesso's own record
/// types is added or changes.
const FORMAT: i64 = 2;

/// `document` has one row: its id, the computer it is open on, and the [`identity`] of the file that
/// one writes, empty in a copy or if unknown. `computers` has up to when what each wrote was seen.
/// `own` is when this computer last wrote the record, to find what to send.
///
/// `link` has one row, about the shared folder, which is `NULL` while there is none: the last file
/// sent, with its random mark, the mark of the one being sent, and up to when what this computer
/// wrote is in them. `read` has the last file read of each other computer, and `waiting` the records
/// that arrived with a declaration that isn't the one here.
const TABLES: &str = "
CREATE TABLE document (id TEXT NOT NULL, computer TEXT NOT NULL, file TEXT NOT NULL) STRICT;
CREATE TABLE computers (id TEXT PRIMARY KEY, seen INTEGER NOT NULL) STRICT;
CREATE TABLE records (
  id TEXT PRIMARY KEY, type TEXT NOT NULL, fields TEXT NOT NULL, changed TEXT NOT NULL,
  marks TEXT, deleted TEXT, restored TEXT, note TEXT, own INTEGER NOT NULL
) STRICT;
CREATE INDEX own ON records (own);
CREATE TABLE record_types (
  name TEXT PRIMARY KEY, version INTEGER NOT NULL, fields TEXT NOT NULL, key TEXT NOT NULL
) STRICT;
CREATE TABLE link (
  folder TEXT, number INTEGER NOT NULL, mark TEXT NOT NULL, next TEXT NOT NULL,
  sent INTEGER NOT NULL, before INTEGER NOT NULL
) STRICT;
CREATE TABLE read (computer TEXT PRIMARY KEY, number INTEGER NOT NULL, name TEXT NOT NULL) STRICT;
CREATE TABLE waiting (
  type TEXT NOT NULL, version INTEGER NOT NULL, fields TEXT NOT NULL, key TEXT NOT NULL,
  id TEXT NOT NULL, record TEXT NOT NULL, PRIMARY KEY (type, version, fields, key, id)
) STRICT;
";

/// A change to write. Each replaces the one of the same row.
pub enum Change {
    Put(Id, Marked),
    Declare(Name, RecordType),
    Seen(Computer, i64),
    /// Before the [`Seen`](Self::Seen) of a computer that isn't known any more.
    NoneSeen,
    /// The computer that writes from now on, and its file if that is another one. It has sent
    /// nothing yet.
    Move(Computer, Option<String>),
    /// The document is this one from now on, and `true` if all it had goes.
    Adopt(String, bool),
    /// The shared folder.
    Link(Option<String>),
    /// The last file read of a computer, and the name in it.
    Read(Computer, i64, String),
    /// Something with another declaration, together with what was already waiting of it.
    Wait(Name, RecordType, Id, Marked),
    /// All that waited for this declaration was taken in.
    Waited(Name, RecordType),
}

impl Change {
    /// The table and the row it writes. The order is that in which they are written.
    pub fn key(&self) -> (&'static str, Arc<str>) {
        match self {
            Self::Adopt(..) => ("adopt", "".into()),
            Self::NoneSeen => ("computers", "".into()),
            Self::Link(_) => ("link", "".into()),
            Self::Read(computer, ..) => ("read", computer.clone()),
            Self::Wait(name, declared, id, marked) => {
                // Those of several computers are joined on disk.
                let from = marked.changed.iter().chain(&marked.deleted);
                let from: Vec<_> = from.collect();
                let row = format!("{} {id} {from:?}", version(name, declared));
                ("waiting", row.into())
            }
            Self::Waited(name, declared) => ("waiting", version(name, declared).into()),
            Self::Put(id, _) => ("records", id.clone()),
            Self::Declare(name, _) => ("record_types", name.clone()),
            Self::Seen(computer, _) => ("computers", computer.clone()),
            Self::Move(..) => ("document", "".into()),
        }
    }
}

fn version(name: &str, declared: &RecordType) -> String {
    let (fields, key) = json::write_declaration(declared);
    format!("{name} {} {fields} {key}", declared.version)
}

/// Connects without changing anything, not even on closing: by default SQLite would move a `-wal`
/// left by a crash into the file. The lock is taken with the first read.
pub fn connect(path: &Path, flags: OpenFlags) -> Result<Connection, Error> {
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::ZERO)?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    db.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
    Ok(db)
}

/// Opens the document, or creates it if the file is missing or empty.
pub fn open(path: &Path) -> Result<(Connection, Document), Error> {
    let db = connect(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    let tables = || {
        db.query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
            row.get::<_, i64>(0)
        })
    };
    // The version first: this SQLite may not understand the tables of a newer Nesso.
    let document = if format(&db)? == 0 && tables()? == 0 {
        set_up(&db)?;
        // Without a computer yet, as a copy: see `moved`.
        db.execute_batch(&format!(
            "BEGIN; {TABLES} INSERT INTO document VALUES ('{}', '', '');
             INSERT INTO link VALUES (NULL, 0, '', '', 0, 0);
             PRAGMA user_version = {FORMAT}; COMMIT",
            new_id()?
        ))?;
        read(&db)?
    } else {
        let document = read(&db)?;
        set_up(&db)?;
        document
    };
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
    Ok((db, document))
}

/// Moves the document to a new computer if this isn't the file that the last one wrote: two with one
/// id could write different things with the same mark, and nobody could tell them apart. So without
/// an identity it moves at every opening: one computer too many loses nothing. Until what it
/// returns is written nothing is, so stopping here is safe.
pub fn moved(
    db: &Connection,
    file: Option<String>,
    document: &mut Document,
) -> Result<Option<Change>, Error> {
    let known: String = db.query_row("SELECT file FROM document", [], |row| row.get(0))?;
    if file.as_ref() == Some(&known) {
        return Ok(None);
    }
    let computer = new_computer()?;
    document.move_to(computer.clone());
    Ok(Some(Change::Move(computer, Some(file.unwrap_or_default()))))
}

/// The end of a UUID, all random: it is in each record at least once.
pub fn new_computer() -> Result<Computer, Error> {
    Ok(new_id()?[24..].into())
}

/// The local identity of a file, kept only in the database.
#[cfg(unix)]
pub fn file_identity(path: &Path) -> io::Result<Option<String>> {
    use std::os::unix::fs::MetadataExt;
    let file = fs::metadata(path)?;
    Ok(identity(file.ino(), file.created()))
}

#[cfg(windows)]
pub fn file_identity(path: &Path) -> io::Result<Option<String>> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let made = fs::metadata(path)?.created();
    Ok((|| {
        let made = made.ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
        let computer = std::env::var("COMPUTERNAME").ok()?;
        if made == 0 || computer.is_empty() {
            return None;
        }
        let path = path.canonicalize().ok()?;
        let mut identity = DefaultHasher::new();
        (made, computer, path).hash(&mut identity);
        Some(format!("{:016x}", identity.finish()))
    })())
}

/// What no copy of the file has, even in its place: its number on the disk and when it was made.
/// `None` where the system doesn't know when, or says zero: two disks can have the same number.
/// Not the number of the disk, which can change each time it is connected.
#[cfg(any(unix, test))]
pub fn identity(number: u64, made: io::Result<std::time::SystemTime>) -> Option<String> {
    let made = made.ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    (made > 0).then(|| format!("{number} {made}"))
}

/// Copies the document to a file that isn't there. The copy belongs to no computer, also if its
/// content is then written over the document, whose file would stay the same.
pub fn copy(db: &Connection, to: &str) -> Result<(), Error> {
    db.execute("VACUUM INTO ?1", [to]).map_err(disk)?;
    let copy = connect(to.as_ref(), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    // Without a journal, which could outlive a crash and be applied to the next copy.
    copy.pragma_update(None, "journal_mode", "OFF")?;
    copy.execute("UPDATE document SET file = ''", [])?;
    Ok(())
}

/// On macOS a plain `fsync` can lose or reorder writes in a power loss. The exclusive lock set by
/// [`connect`] also avoids a memory-mapped file, which crashes the app if the disk disappears.
fn set_up(db: &Connection) -> Result<(), Error> {
    db.pragma_update(None, "fullfsync", true)?;
    db.pragma_update(None, "checkpoint_fullfsync", true)?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "FULL")?;
    Ok(())
}

fn format(db: &Connection) -> Result<i64, Error> {
    Ok(db.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Checks the whole file, then reads it. Changes nothing.
pub fn read(db: &Connection) -> Result<Document, Error> {
    match format(db)? {
        FORMAT => {}
        newer if newer > FORMAT => {
            return Err(Error::new(
                ErrorCode::NewerFormat,
                "The document was saved by a newer Nesso; update this one to open it",
            ));
        }
        0 => return Err(damaged("it isn't a Nesso document")),
        _ => {
            let reason = "it was saved by an earlier Nesso";
            return Err(Error::because(ErrorCode::OlderFormat, reason, |_| {
                "The document was saved by an earlier Nesso, and this one can't read it; export its \
                 projects with that one, or start from empty: it is set aside, not deleted"
                    .into()
            }));
        }
    }
    // Reading the rows wouldn't notice a damaged index, and then every write would fail.
    let check: String = db.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(damaged(check));
    }

    let mut types = Vec::new();
    let query = "SELECT name, version, fields, key FROM record_types";
    each(db, query, |row| {
        let name: Name = row.get::<_, String>(0)?.into();
        let declared = json::read_declaration(row.get(1)?, text(row, 2)?, text(row, 3)?)
            .map_err(|error| damaged(format!("record type {name}: {error}")))?;
        types.push((name, declared));
        Ok(())
    })?;

    let query = "SELECT computer FROM document";
    let computer: String = db.query_row(query, [], |row| row.get(0))?;
    let mut document = Document::open(computer.into(), types).map_err(damaged)?;
    let seen = seen(db)?;
    let mut records = BTreeMap::new();
    each(db, SELECT_RECORDS, |row| {
        let id: Id = text(row, 0)?.into();
        let type_name: Name = text(row, 1)?.into();
        let columns = record_columns(row)?;
        let declared = document.record_type(&type_name).map_err(damaged)?;
        let marked = json::read_marked(type_name, columns, declared)
            .map_err(|error| damaged(format!("record {id:?}: {error}")))?;
        records.insert(id, marked);
        Ok(())
    })?;
    document.merge(None, &seen, records).map_err(damaged)?;
    Ok(document)
}

/// Up to when what each computer wrote was seen.
pub fn seen(db: &Connection) -> Result<Seen, Error> {
    let mut seen = Seen::new();
    each(db, "SELECT id, seen FROM computers", |row| {
        seen.insert(text(row, 0)?.into(), row.get(1)?);
        Ok(())
    })?;
    Ok(seen)
}

pub fn each(
    db: &Connection,
    query: &str,
    mut row: impl FnMut(&Row) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut query = db.prepare(query)?;
    let mut rows = query.query([])?;
    while let Some(it) = rows.next()? {
        row(it)?;
    }
    Ok(())
}

pub const SELECT_RECORDS: &str =
    "SELECT id, type, fields, changed, marks, deleted, restored, note FROM records";

pub fn record_columns<'a>(row: &'a Row<'_>) -> Result<Columns<&'a str>, Error> {
    Ok(Columns {
        fields: text(row, 2)?,
        changed: text(row, 3)?,
        marks: optional(row, 4)?,
        deleted: optional(row, 5)?,
        restored: optional(row, 6)?,
        note: optional(row, 7)?,
    })
}

pub fn text<'a>(row: &'a rusqlite::Row, column: usize) -> Result<&'a str, Error> {
    row.get_ref(column)?.as_str().map_err(damaged)
}

pub fn optional<'a>(row: &'a rusqlite::Row, column: usize) -> Result<Option<&'a str>, Error> {
    row.get_ref(column)?.as_str_or_null().map_err(damaged)
}

/// Writes the changes, each to a row of its own, all or none. Any error is the disk's: restoring a
/// backup, the advice for a damaged document, would lose what is still in memory.
pub fn write<'a>(
    db: &mut Connection,
    changes: impl IntoIterator<Item = &'a Change>,
) -> Result<(), Error> {
    try_write(db, changes).map_err(|error| match error.code {
        ErrorCode::Disk => error,
        _ => disk(error.reason.unwrap_or(error.message)),
    })
}

fn try_write<'a>(
    db: &mut Connection,
    changes: impl IntoIterator<Item = &'a Change>,
) -> Result<(), Error> {
    let transaction = db.transaction()?;
    {
        let query = "SELECT computer FROM document";
        let mut computer: String = transaction.query_row(query, [], |row| row.get(0))?;
        let mut put = transaction
            .prepare("REPLACE INTO records VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)")?;
        let mut declare =
            transaction.prepare("REPLACE INTO record_types VALUES (?1, ?2, ?3, ?4)")?;
        let mut see = transaction.prepare("REPLACE INTO computers VALUES (?1, ?2)")?;
        for change in changes {
            match change {
                Change::Put(id, marked) => {
                    let it = json::write_marked(marked);
                    let own = [&marked.changed, &marked.deleted].map(|it| it.get(&*computer));
                    put.execute(params![
                        id,
                        marked.type_name,
                        it.fields,
                        it.changed,
                        it.marks,
                        it.deleted,
                        it.restored,
                        it.note,
                        own.into_iter().flatten().max().unwrap_or(&0),
                    ])?
                }
                Change::Declare(name, declared) => {
                    let (fields, key) = json::write_declaration(declared);
                    declare.execute(params![name, declared.version, fields, key])?
                }
                Change::Seen(computer, time) => see.execute(params![computer, time])?,
                Change::NoneSeen => transaction.execute("DELETE FROM computers", [])?,
                Change::Move(to, file) => {
                    computer = to.to_string();
                    let sql = "UPDATE link
                        SET number = 0, mark = '', next = '', sent = 0, before = 0";
                    transaction.execute(sql, [])?;
                    transaction.execute(
                        "UPDATE document SET computer = ?1, file = coalesce(?2, file)",
                        params![to, file],
                    )?
                }
                Change::Adopt(document, empty) => {
                    transaction.execute("UPDATE document SET id = ?1", [document])?;
                    let tables = if *empty {
                        &["read", "waiting", "computers", "records"][..]
                    } else {
                        &["read"]
                    };
                    for table in tables {
                        transaction.execute(&format!("DELETE FROM {table}"), [])?;
                    }
                    0
                }
                Change::Link(folder) => {
                    transaction.execute("UPDATE link SET folder = ?1", [folder])?
                }
                Change::Read(computer, number, name) => transaction.execute(
                    "REPLACE INTO read VALUES (?1, ?2, ?3)",
                    params![computer, number, name],
                )?,
                Change::Wait(name, declared, id, marked) => {
                    let (fields, key) = json::write_declaration(declared);
                    let row = params![name, declared.version, fields, key, id];
                    let query = "SELECT record FROM waiting
                        WHERE (type, version, fields, key, id) = (?1, ?2, ?3, ?4, ?5)";
                    let known = transaction.query_row(query, row, |row| row.get::<_, String>(0));
                    let mut marked = marked.clone();
                    if let Some(known) = known.optional()? {
                        let known = json::read_record(name.clone(), &known, declared);
                        marked.join(known.map_err(damaged)?);
                    }
                    let record = json::write_record(&json::write_marked(&marked));
                    transaction.execute(
                        "REPLACE INTO waiting VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![name, declared.version, fields, key, id, record],
                    )?
                }
                Change::Waited(name, declared) => {
                    let (fields, key) = json::write_declaration(declared);
                    transaction.execute(
                        "DELETE FROM waiting WHERE (type, version, fields, key) = (?1, ?2, ?3, ?4)",
                        params![name, declared.version, fields, key],
                    )?
                }
            };
        }
    }
    Ok(transaction.commit()?)
}
