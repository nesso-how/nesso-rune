//! The SQLite file: how it is opened, read, and written.
//!
//! Never open `nesso.db` with `std::fs`: closing that file would drop the lock that SQLite holds on
//! it for the whole process.

use super::json::{self, Columns};
use crate::{
    Error, ErrorCode,
    commands::new_id,
    error::{damaged, disk},
};
use nesso_core::{Computer, Document, Id, Marked, Name, RecordType, Seen};
use rusqlite::{Connection, OpenFlags, config::DbConfig, params};
use std::{
    collections::BTreeMap,
    io,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Goes up whenever an older Nesso couldn't read the data, so also when one of Nesso's own record
/// types is added or changes.
const FORMAT: i64 = 2;

/// `document` has one row: its id, the computer it is open on, and the [`identity`] of the file that
/// one writes, empty in a copy or if unknown. `computers` has up to when what each wrote was seen.
const TABLES: &str = "
CREATE TABLE document (id TEXT NOT NULL, computer TEXT NOT NULL, file TEXT NOT NULL) STRICT;
CREATE TABLE computers (id TEXT PRIMARY KEY, seen INTEGER NOT NULL) STRICT;
CREATE TABLE records (
  id TEXT PRIMARY KEY, type TEXT NOT NULL, fields TEXT NOT NULL, changed TEXT NOT NULL,
  marks TEXT, deleted TEXT, restored TEXT, note TEXT
) STRICT;
CREATE TABLE record_types (
  name TEXT PRIMARY KEY, version INTEGER NOT NULL, fields TEXT NOT NULL, key TEXT NOT NULL
) STRICT;
";

/// A change to write. Each replaces the one of the same row.
pub enum Change {
    Put(Id, Marked),
    Declare(Name, RecordType),
    Seen(Computer, i64),
    /// The computer that writes from now on, and its file.
    Move(Computer, String),
}

impl Change {
    /// The table and the row it writes.
    pub fn key(&self) -> (&'static str, Arc<str>) {
        match self {
            Self::Put(id, _) => ("records", id.clone()),
            Self::Declare(name, _) => ("record_types", name.clone()),
            Self::Seen(computer, _) => ("computers", computer.clone()),
            Self::Move(..) => ("document", "".into()),
        }
    }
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
/// an identity it moves at every opening: one computer too many only takes a row. Until what it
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
    // The end of a UUID, all random: it is in each record at least once.
    let computer: Computer = new_id()?[24..].into();
    document.move_to(computer.clone());
    Ok(Some(Change::Move(computer, file.unwrap_or_default())))
}

/// What no copy of the file has, even in its place: its number on the disk and when it was made.
/// `None` where the system doesn't know when, or says zero: two disks can have the same number.
/// Not the number of the disk, which can change each time it is connected.
pub fn identity(number: u64, made: io::Result<SystemTime>) -> Option<String> {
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
    let mut query = db.prepare("SELECT name, version, fields, key FROM record_types")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let name: Name = row.get::<_, String>(0)?.into();
        let declared = json::read_declaration(row.get(1)?, text(row, 2)?, text(row, 3)?)
            .map_err(|error| damaged(format!("record type {name}: {error}")))?;
        types.push((name, declared));
    }

    let query = "SELECT computer FROM document";
    let computer: String = db.query_row(query, [], |row| row.get(0))?;
    let mut document = Document::open(computer.into(), types).map_err(damaged)?;
    let mut seen = Seen::new();
    let mut query = db.prepare("SELECT id, seen FROM computers")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        seen.insert(text(row, 0)?.into(), row.get(1)?);
    }
    let mut records = BTreeMap::new();
    let mut query = db
        .prepare("SELECT id, type, fields, changed, marks, deleted, restored, note FROM records")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let id: Id = text(row, 0)?.into();
        let type_name: Name = text(row, 1)?.into();
        let columns = Columns {
            fields: text(row, 2)?,
            changed: text(row, 3)?,
            marks: optional(row, 4)?,
            deleted: optional(row, 5)?,
            restored: optional(row, 6)?,
            note: optional(row, 7)?,
        };
        let declared = document.record_type(&type_name).map_err(damaged)?;
        let marked = json::read_marked(type_name, columns, declared)
            .map_err(|error| damaged(format!("record {id:?}: {error}")))?;
        records.insert(id, marked);
    }
    document.merge(None, &seen, records).map_err(damaged)?;
    Ok(document)
}

fn text<'a>(row: &'a rusqlite::Row, column: usize) -> Result<&'a str, Error> {
    row.get_ref(column)?.as_str().map_err(damaged)
}

fn optional<'a>(row: &'a rusqlite::Row, column: usize) -> Result<Option<&'a str>, Error> {
    row.get_ref(column)?.as_str_or_null().map_err(damaged)
}

/// Writes the changes, each to a row of its own, all or none. Any error is the disk's: restoring a
/// backup, the advice for a damaged document, would lose what is still in memory.
pub fn write<'a>(
    db: &mut Connection,
    changes: impl IntoIterator<Item = &'a Change>,
) -> Result<(), Error> {
    try_write(db, changes).map_err(disk)
}

fn try_write<'a>(
    db: &mut Connection,
    changes: impl IntoIterator<Item = &'a Change>,
) -> rusqlite::Result<()> {
    let transaction = db.transaction()?;
    {
        let mut put =
            transaction.prepare("REPLACE INTO records VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)")?;
        let mut declare =
            transaction.prepare("REPLACE INTO record_types VALUES (?1, ?2, ?3, ?4)")?;
        let mut see = transaction.prepare("REPLACE INTO computers VALUES (?1, ?2)")?;
        for change in changes {
            match change {
                Change::Put(id, marked) => {
                    let it = json::write_marked(marked);
                    put.execute(params![
                        id,
                        marked.type_name,
                        it.fields,
                        it.changed,
                        it.marks,
                        it.deleted,
                        it.restored,
                        it.note,
                    ])?
                }
                Change::Declare(name, declared) => {
                    let (fields, key) = json::write_declaration(declared);
                    declare.execute(params![name, declared.version, fields, key])?
                }
                Change::Seen(computer, time) => see.execute(params![computer, time])?,
                Change::Move(computer, file) => transaction.execute(
                    "UPDATE document SET computer = ?1, file = ?2",
                    params![computer, file],
                )?,
            };
        }
    }
    transaction.commit()
}
