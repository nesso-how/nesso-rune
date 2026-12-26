//! A file in the shared folder: what one computer sends to the others. `ARCHITECTURE.md` has an
//! example.
//!
//! What it reads was written by someone else, so nothing in it is trusted.

use super::super::{
    database,
    json::{self, Columns, Parts, all_known, invalid, parts, read_times, take, times},
};
use crate::{Error, error::damaged, plugins::is_line};
use nesso_core::{Computer, FieldKind, Id, Marked, Name, RecordType, Seen, nesso_types};
use rusqlite::{Connection, Row};
use serde_json::{json, value::RawValue};
use std::collections::BTreeMap;

/// Goes up whenever an older Nesso couldn't read the files, so also with one of Nesso's own record
/// types, like that of the document.
const FORMAT: i64 = 1;
const LONGEST_NAME: usize = 100;

/// Everything but the records.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub document: String,
    pub computer: Computer,
    /// For people.
    pub name: String,
    pub number: i64,
    /// Random, to tell this file from another with the same number.
    pub mark: String,
    /// With all that the computer has, and not only what it wrote after the file before.
    pub full: bool,
    /// What whoever has read it has seen, together with the files before unless it is full.
    pub seen: Seen,
}

/// The records of one declaration. A type can have two: what waits is sent on as it arrived.
#[derive(Debug)]
pub struct Group {
    pub name: Name,
    pub declared: RecordType,
    pub records: Vec<(Id, Marked)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Unreadable {
    /// It ends too early: the rest can still be on its way.
    Partial,
    Newer,
    Damaged(String),
}

pub fn read_head(text: &str) -> Result<(Head, &str), Unreadable> {
    let mut it = parts(text).map_err(|error| {
        if error.is_eof() {
            Unreadable::Partial
        } else {
            Unreadable::Damaged(invalid(error))
        }
    })?;
    // First, because the rest of a newer one can be anything.
    let format = it.remove("format").and_then(|it| it.get().parse().ok());
    if format.is_some_and(|format: i64| format > FORMAT) {
        return Err(Unreadable::Newer);
    }
    if format != Some(FORMAT) {
        let reason = "it isn't a file of a Nesso document";
        return Err(Unreadable::Damaged(reason.into()));
    }
    head(it).map_err(Unreadable::Damaged)
}

/// The head, and the groups as they are written.
fn head(mut it: Parts<'_>) -> Result<(Head, &str), String> {
    let text = |json: &str| serde_json::from_str::<String>(json).map_err(invalid);
    let head = Head {
        document: text(take(&mut it, "document")?)?,
        computer: text(take(&mut it, "computer")?)?.into(),
        name: text(take(&mut it, "name")?)?,
        number: serde_json::from_str(take(&mut it, "number")?).map_err(invalid)?,
        mark: text(take(&mut it, "mark")?)?,
        full: serde_json::from_str(take(&mut it, "full")?).map_err(invalid)?,
        seen: read_times(take(&mut it, "seen")?)?,
    };
    let groups = take(&mut it, "types")?;
    all_known(&it)?;
    if !is_name(&head.name) {
        return Err("the name of the computer can't be shown".into());
    }
    // Only a full one has what others wrote.
    if !head.full && head.seen.keys().any(|it| *it != head.computer) {
        return Err("it says that it has what other computers wrote".into());
    }
    Ok((head, groups))
}

pub fn is_name(name: &str) -> bool {
    !name.trim().is_empty() && is_line(name, LONGEST_NAME, &[])
}

pub fn read_groups(groups: &str) -> Result<Vec<Group>, String> {
    let groups: Vec<&RawValue> = serde_json::from_str(groups).map_err(invalid)?;
    let groups = groups.into_iter().map(|group| {
        let mut it = parts(group.get()).map_err(invalid)?;
        let name = serde_json::from_str::<String>(take(&mut it, "type")?);
        let name: Name = name.map_err(invalid)?.into();
        let version = serde_json::from_str(take(&mut it, "version")?).map_err(invalid)?;
        let (fields, key) = (take(&mut it, "fields")?, take(&mut it, "key")?);
        let declared = json::read_declaration(version, fields, key);
        let declared = declared.map_err(|error| format!("record type {name}: {error}"))?;
        let own = nesso_types().remove(&name);
        if own.is_some_and(|own| own != declared) {
            return Err(format!("record type {name} isn't the one of Nesso"));
        }
        let records = parts(take(&mut it, "records")?).map_err(invalid)?;
        all_known(&it)?;
        let records = records.into_iter().map(|(id, record)| {
            let record = json::read_record(name.clone(), record.get(), &declared);
            let record = record.map_err(|error| format!("record {id:?}: {error}"))?;
            Ok((id.into(), record))
        });
        Ok(Group {
            records: records.collect::<Result<_, String>>()?,
            name,
            declared,
        })
    });
    groups.collect()
}

/// The file with what is on disk: all of it if `head` is of a full one, or what the computer wrote
/// after this time. `head.seen` must be what is on disk too.
pub fn write(db: &Connection, head: &Head, after: i64) -> Result<String, Error> {
    let mut types = nesso_types();
    let query = "SELECT version, fields, key, name FROM record_types";
    each(db, query, |row| {
        types.insert(row.get::<_, String>(3)?.into(), declaration(row)?);
        Ok(())
    })?;
    let mut records: BTreeMap<Name, Vec<String>> = BTreeMap::new();
    let columns = "SELECT type, id, fields, changed, marks, deleted, restored, note FROM records";
    let query = if head.full {
        columns.into()
    } else {
        format!("{columns} WHERE own > {after}")
    };
    each(db, &query, |row| {
        let (name, id) = (database::text(row, 0)?, database::text(row, 1)?);
        let columns = Columns {
            fields: database::text(row, 2)?,
            changed: database::text(row, 3)?,
            marks: database::optional(row, 4)?,
            deleted: database::optional(row, 5)?,
            restored: database::optional(row, 6)?,
            note: database::optional(row, 7)?,
        };
        let record = if head.full {
            json::write_record(&columns)
        } else {
            let marked = json::read_marked(name.into(), columns, &types[name]).map_err(damaged)?;
            let Some(new) = marked.since(&head.computer, after) else {
                return Ok(());
            };
            json::write_record(&json::write_marked(&new))
        };
        let records = records.entry(name.into()).or_default();
        records.push(format!("{}:{record}", json!(id)));
        Ok(())
    })?;
    let mut groups = Vec::new();
    let group = |name: &str, (version, fields, key): (u32, &str, &str), records: &[String]| {
        format!(
            "{{\"type\":{},\"version\":{version},\"fields\":{fields},\"key\":{key},\
             \"records\":{{\n{}}}}}",
            json!(name),
            records.join(",\n")
        )
    };
    // First what the others need, so that they don't all appear at once when it arrives.
    let mut ordered: Vec<_> = records.iter().collect();
    ordered.sort_by_key(|(name, _)| {
        let fields = types[*name].fields.values();
        let needs = fields.filter(|it| matches!(it.kind, FieldKind::Ref(_)));
        (name.contains('.'), needs.count())
    });
    for (name, records) in ordered {
        let (fields, key) = json::write_declaration(&types[name]);
        groups.push(group(name, (types[name].version, &fields, &key), records));
    }
    if head.full {
        let query = "SELECT version, fields, key, type, id, record FROM waiting
            ORDER BY type, version, fields, key";
        let mut waiting: BTreeMap<_, Vec<String>> = BTreeMap::new();
        each(db, query, |row| {
            let text = |column| Ok::<_, Error>(database::text(row, column)?.to_owned());
            let declared = (text(3)?, row.get::<_, u32>(0)?, text(1)?, text(2)?);
            let record = format!("{}:{}", json!(text(4)?), text(5)?);
            waiting.entry(declared).or_default().push(record);
            Ok(())
        })?;
        for ((name, version, fields, key), records) in &waiting {
            groups.push(group(name, (*version, fields, key), records));
        }
    }
    Ok(format!(
        "{{\"format\":{FORMAT},\"document\":{},\"computer\":{},\"name\":{},\"number\":{},\
         \"mark\":{},\"full\":{},\"seen\":{},\"types\":[\n{}]}}",
        json!(head.document),
        json!(*head.computer),
        json!(head.name),
        head.number,
        json!(head.mark),
        head.full,
        json!(times(&head.seen)),
        groups.join(",\n")
    ))
}

/// What waited for a declaration that is now the one here.
pub fn arrived(db: &Connection) -> Result<Option<Group>, Error> {
    let known = "WHERE (type, version, fields, key) IN
        (SELECT name, version, fields, key FROM record_types)";
    Ok(waiting(db, known)?.into_iter().next())
}

pub fn waiting(db: &Connection, which: &str) -> Result<Vec<Group>, Error> {
    let query = format!(
        "SELECT version, fields, key, type, id, record FROM waiting {which}
         ORDER BY type, version, fields, key"
    );
    let mut groups: Vec<Group> = Vec::new();
    each(db, &query, |row| {
        let (name, declared) = (database::text(row, 3)?, declaration(row)?);
        let record = json::read_record(name.into(), database::text(row, 5)?, &declared);
        let record = (database::text(row, 4)?.into(), record.map_err(damaged)?);
        match groups.last_mut() {
            Some(last) if *last.name == *name && last.declared == declared => {
                last.records.push(record);
            }
            _ => groups.push(Group {
                name: name.into(),
                declared,
                records: vec![record],
            }),
        }
        Ok(())
    })?;
    Ok(groups)
}

/// From the first three columns.
fn declaration(row: &Row) -> Result<RecordType, Error> {
    let (fields, key) = (database::text(row, 1)?, database::text(row, 2)?);
    json::read_declaration(row.get(0)?, fields, key).map_err(damaged)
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
