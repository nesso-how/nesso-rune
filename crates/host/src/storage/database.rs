//! The SQLite file: how it is opened, read, and written.
//!
//! Never open `nesso.db` with `std::fs`: closing that file would drop the lock that SQLite holds on
//! it for the whole process.

use super::json;
use crate::{
    Error, ErrorCode,
    error::{damaged, disk},
};
use nesso_core::{Document, Id, Name, Originals, Record, RecordType};
use rusqlite::{Connection, OpenFlags, config::DbConfig, params};
use std::{path::Path, sync::Arc, time::Duration};

/// Goes up whenever an older Nesso couldn't read the data, so also when one of Nesso's own record
/// types is added or changes.
const FORMAT: i64 = 1;

/// The computer in the marks, which are in memory only until they have a place in the file.
const HERE: &str = "here";

const TABLES: &str = "
CREATE TABLE records (
  id TEXT PRIMARY KEY, type TEXT NOT NULL, version INTEGER NOT NULL, fields TEXT NOT NULL
) STRICT;
CREATE TABLE record_types (
  name TEXT PRIMARY KEY, version INTEGER NOT NULL, fields TEXT NOT NULL, key TEXT NOT NULL
) STRICT;
";

/// A change to write. A record or a declaration replaces the one with its id or name.
pub enum Change {
    Put(Arc<Record>),
    Delete(Id),
    Declare(Name, RecordType),
}

impl Change {
    /// The table and the row it writes.
    pub fn key(&self) -> (&'static str, Arc<str>) {
        match self {
            Self::Put(record) => ("records", record.id.clone()),
            Self::Delete(id) => ("records", id.clone()),
            Self::Declare(name, _) => ("record_types", name.clone()),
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
        db.execute_batch(&format!(
            "BEGIN; {TABLES} PRAGMA user_version = {FORMAT}; COMMIT"
        ))?;
        Document::open(HERE.into(), [], [])?
    } else {
        let document = read(&db)?;
        set_up(&db)?;
        document
    };
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
    Ok((db, document))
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
        _ => return Err(damaged("it isn't a Nesso document")),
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

    // Knows every declaration, Nesso's own included, before there are records.
    let declarations = Document::open(HERE.into(), types.clone(), []).map_err(damaged)?;
    let mut records = Vec::new();
    let mut query = db.prepare("SELECT id, type, version, fields FROM records")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let id: Id = text(row, 0)?.into();
        let type_name: Name = text(row, 1)?.into();
        let declared = declarations.record_type(&type_name).map_err(damaged)?;
        let fields = json::read_fields(text(row, 3)?, declared)
            .map_err(|error| damaged(format!("record {id:?}: {error}")))?;
        records.push(Record {
            id,
            type_name,
            version: row.get(2)?,
            fields,
            originals: Originals::new(),
        });
    }
    Document::open(HERE.into(), types, records).map_err(damaged)
}

fn text<'a>(row: &'a rusqlite::Row, column: usize) -> Result<&'a str, Error> {
    row.get_ref(column)?.as_str().map_err(damaged)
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
        let mut put = transaction.prepare("REPLACE INTO records VALUES (?1, ?2, ?3, ?4)")?;
        let mut delete = transaction.prepare("DELETE FROM records WHERE id = ?1")?;
        let mut declare =
            transaction.prepare("REPLACE INTO record_types VALUES (?1, ?2, ?3, ?4)")?;
        for change in changes {
            match change {
                Change::Put(record) => {
                    let fields = json::write_fields(&record.fields);
                    put.execute(params![record.id, record.type_name, record.version, fields])?
                }
                Change::Delete(id) => delete.execute([id])?,
                Change::Declare(name, declared) => {
                    let (fields, key) = json::write_declaration(declared);
                    declare.execute(params![name, declared.version, fields, key])?
                }
            };
        }
    }
    transaction.commit()
}
