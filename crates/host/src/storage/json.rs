//! Records and declarations as JSON. A plugin's manifest declares fields in the same form.

use nesso_core::{
    Field, FieldKind, Fields, Mark, Marked, Name, Note, RecordType, Seen, Value, Version,
};
use serde_json::{Map, Value as Json, json, value::RawValue};
use std::{collections::BTreeMap, iter, sync::Arc};

/// The columns of a record after its id and its type. A missing one is empty.
pub struct Columns<S> {
    /// `null` for one that was cleared.
    pub fields: S,
    pub changed: S,
    /// Which fields each mark is of, without the one of the last change.
    pub marks: Option<S>,
    pub deleted: Option<S>,
    pub restored: Option<S>,
    pub note: Option<S>,
}

pub type Times<S> = BTreeMap<S, i64>;
type Marks<S> = Vec<(S, i64, Vec<S>)>;
/// The versions, what they replaced, and who accepted what.
type Texts<S> = (
    BTreeMap<S, (i64, Option<S>, Vec<(S, i64, Option<S>)>)>,
    Times<S>,
    BTreeMap<S, (i64, Times<S>)>,
);

pub fn write_marked(marked: &Marked) -> Columns<String> {
    let last = last_change(&marked.changed);
    let mut marks: BTreeMap<&Mark, Vec<&str>> = BTreeMap::new();
    for (name, (_, mark)) in &marked.fields {
        if Some(mark) != last.as_ref() {
            marks.entry(mark).or_default().push(name);
        }
    }
    let marks: Marks<&str> = marks
        .into_iter()
        .map(|(mark, names)| (&*mark.computer, mark.time, names))
        .collect();
    let fields = marked.fields.iter();
    let fields = fields.map(|(name, (value, _))| {
        let value = value.as_ref().map_or(Json::Null, write_value);
        (name.to_string(), value)
    });
    let some = |seen: &Seen| (!seen.is_empty()).then(|| json!(times(seen)).to_string());
    Columns {
        fields: Json::Object(fields.collect()).to_string(),
        changed: json!(times(&marked.changed)).to_string(),
        marks: (!marks.is_empty()).then(|| json!(marks).to_string()),
        deleted: some(&marked.deleted),
        restored: some(&marked.restored),
        note: (marked.note != Note::default()).then(|| write_note(&marked.note)),
    }
}

fn write_note(note: &Note) -> String {
    let versions = note.versions.iter().map(|(computer, version)| {
        let originals = version.originals.iter();
        let originals = originals.map(|(mark, text)| (&*mark.computer, mark.time, text.as_deref()));
        let version = (version.time, version.text.as_deref(), originals.collect());
        (&**computer, version)
    });
    let accepted = note.accepted.iter();
    let accepted = accepted.map(|(computer, (time, seen))| (&**computer, (*time, times(seen))));
    let texts: Texts<&str> = (
        versions.collect(),
        times(&note.replaced),
        accepted.collect(),
    );
    json!(texts).to_string()
}

pub fn read_marked(
    type_name: Name,
    columns: Columns<&str>,
    declared: &RecordType,
) -> Result<Marked, String> {
    let changed = read_times(columns.changed)?;
    let mut marks = BTreeMap::new();
    let groups = columns.marks.unwrap_or("[]");
    let groups: Marks<String> = serde_json::from_str(groups).map_err(invalid)?;
    for (computer, time, names) in groups {
        let computer = computer.into();
        let mark = Mark { time, computer };
        marks.extend(names.into_iter().map(|name| (name, mark.clone())));
    }
    let last = last_change(&changed);
    let fields = object(columns.fields)?.into_iter().map(|(name, json)| {
        let value = match json {
            Json::Null => None,
            json => Some(read_value(&name, &json, declared)?),
        };
        let mark = marks.remove(&name).or_else(|| last.clone());
        let mark = mark.ok_or_else(|| format!("{name} has no mark"))?;
        Ok((name.into(), (value, mark)))
    });
    let fields = fields.collect::<Result<_, String>>()?;
    let some = |json: Option<&str>| json.map_or(Ok(Seen::new()), read_times);
    Ok(Marked {
        type_name,
        fields,
        note: columns.note.map_or(Ok(Note::default()), read_note)?,
        changed,
        deleted: some(columns.deleted)?,
        restored: some(columns.restored)?,
    })
}

/// A record in one text, with the columns it has.
pub fn write_record<S: AsRef<str>>(it: &Columns<S>) -> String {
    let mut json = format!(
        r#"{{"fields":{},"changed":{}"#,
        it.fields.as_ref(),
        it.changed.as_ref()
    );
    let others = [&it.marks, &it.deleted, &it.restored, &it.note];
    for (name, column) in iter::zip(["marks", "deleted", "restored", "note"], others) {
        if let Some(column) = column {
            json.extend([",\"", name, "\":", column.as_ref()]);
        }
    }
    json + "}"
}

pub fn read_record(type_name: Name, json: &str, declared: &RecordType) -> Result<Marked, String> {
    let mut it = parts(json).map_err(invalid)?;
    let columns = Columns {
        fields: take(&mut it, "fields")?,
        changed: take(&mut it, "changed")?,
        marks: it.remove("marks").map(RawValue::get),
        deleted: it.remove("deleted").map(RawValue::get),
        restored: it.remove("restored").map(RawValue::get),
        note: it.remove("note").map(RawValue::get),
    };
    all_known(&it)?;
    read_marked(type_name, columns, declared)
}

/// What is in an object, each part still as it is written.
pub type Parts<'a> = BTreeMap<String, &'a RawValue>;

pub fn parts(json: &str) -> serde_json::Result<Parts<'_>> {
    serde_json::from_str(json)
}

pub fn take<'a>(parts: &mut Parts<'a>, name: &str) -> Result<&'a str, String> {
    let part = parts.remove(name).map(RawValue::get);
    part.ok_or_else(|| format!("{name} is missing"))
}

/// What is left is a mistake, or a meaning this version doesn't know.
pub fn all_known(parts: &Parts) -> Result<(), String> {
    let unknown = parts.keys().next();
    unknown.map_or(Ok(()), |name| Err(format!("{name} isn't known")))
}

fn read_note(json: &str) -> Result<Note, String> {
    let (versions, replaced, accepted): Texts<String> =
        serde_json::from_str(json).map_err(invalid)?;
    let versions = versions.into_iter().map(|(computer, version)| {
        let (time, text, originals) = version;
        let originals = originals.into_iter().map(|(computer, time, text)| {
            let computer = computer.into();
            (Mark { time, computer }, text.map(Into::into))
        });
        let version = Version {
            time,
            text: text.map(Into::into),
            originals: originals.collect(),
        };
        (computer.into(), version)
    });
    let accepted = accepted.into_iter();
    let accepted = accepted.map(|(computer, (time, seen))| (computer.into(), (time, shared(seen))));
    Ok(Note {
        versions: versions.collect(),
        replaced: shared(replaced),
        accepted: accepted.collect(),
    })
}

/// The mark of what was written with the last change, and so of a record never edited since.
fn last_change(changed: &Seen) -> Option<Mark> {
    let marks = changed.iter().map(|(computer, time)| Mark {
        time: *time,
        computer: computer.clone(),
    });
    marks.max()
}

pub fn times(seen: &Seen) -> Times<&str> {
    let times = seen.iter().map(|(computer, time)| (&**computer, *time));
    times.collect()
}

pub fn read_times(json: &str) -> Result<Seen, String> {
    Ok(shared(serde_json::from_str(json).map_err(invalid)?))
}

fn shared(times: Times<String>) -> Seen {
    let times = times.into_iter();
    times.map(|(it, time)| (Arc::from(it), time)).collect()
}

pub fn write_fields(fields: &Fields) -> String {
    let fields = fields.iter();
    let fields = fields.map(|(name, value)| (name.to_string(), write_value(value)));
    Json::Object(fields.collect()).to_string()
}

fn write_value(value: &Value) -> Json {
    match value {
        Value::Text(text) => json!(**text),
        Value::Number(number) => json!(number),
        Value::Bool(value) => json!(value),
        Value::Date(date) => json!(date),
        Value::Ref(id) => json!({ "@id": **id }),
    }
}

/// Only a date needs its declaration, since in JSON it looks like a number. The core checks the
/// rest.
pub fn read_value(name: &str, json: &Json, declared: &RecordType) -> Result<Value, String> {
    let is_date = || {
        let field = declared.fields.get(name);
        field.is_some_and(|field| field.kind == FieldKind::Date)
    };
    let value = match json {
        Json::String(text) => Some(Value::Text(text.as_str().into())),
        Json::Bool(value) => Some(Value::Bool(*value)),
        Json::Number(date) if is_date() => date.as_i64().map(Value::Date),
        Json::Number(number) => number.as_f64().map(Value::Number),
        Json::Object(object) if object.len() == 1 => object
            .get("@id")
            .and_then(Json::as_str)
            .map(|id| Value::Ref(id.into())),
        _ => None,
    };
    value.ok_or_else(|| format!("{name} can't be {json}"))
}

/// The fields and the key of a declaration, in the shortest form.
pub fn write_declaration(declared: &RecordType) -> (String, String) {
    let json = |field: &Field| {
        let (property, kind) = match &field.kind {
            FieldKind::Text => ("type", "text"),
            FieldKind::Number => ("type", "number"),
            FieldKind::Bool => ("type", "boolean"),
            FieldKind::Date => ("type", "date"),
            FieldKind::Ref(target) => ("ref", &**target),
        };
        match (property, field.required) {
            ("type", true) => json!(kind),
            (_, true) => json!({ property: kind }),
            (_, false) => json!({ property: kind, "optional": true }),
        }
    };
    let fields = declared.fields.iter();
    let fields = fields.map(|(name, field)| (name.to_string(), json(field)));
    let key: Vec<&str> = declared.key.iter().map(|name| &**name).collect();
    (
        Json::Object(fields.collect()).to_string(),
        json!(key).to_string(),
    )
}

pub fn read_declaration(version: u32, fields: &str, key: &str) -> Result<RecordType, String> {
    let fields = object(fields)?.into_iter().map(|(name, json)| {
        let field = read_field(&json).ok_or_else(|| format!("{name} can't be {json}"))?;
        Ok((name.into(), field))
    });
    let key: Vec<String> = serde_json::from_str(key).map_err(invalid)?;
    Ok(RecordType {
        version,
        fields: fields.collect::<Result<_, String>>()?,
        key: key.into_iter().map(Name::from).collect(),
    })
}

/// `"number"`, `{ "type": "number", "optional": true }`, or `{ "ref": "concept" }`.
pub fn read_field(json: &Json) -> Option<Field> {
    let kind = |name: &str| match name {
        "text" => Some(FieldKind::Text),
        "number" => Some(FieldKind::Number),
        "boolean" => Some(FieldKind::Bool),
        "date" => Some(FieldKind::Date),
        _ => None,
    };
    if let Some(name) = json.as_str() {
        let kind = kind(name)?;
        return Some(Field {
            kind,
            required: true,
        });
    }
    let object = json.as_object()?;
    let optional = object.get("optional").map_or(Some(false), Json::as_bool)?;
    let kind = match (object.get("type"), object.get("ref")) {
        (Some(name), None) => kind(name.as_str()?)?,
        (None, Some(target)) => FieldKind::Ref(target.as_str()?.into()),
        _ => return None,
    };
    // Anything else is a mistake, or a meaning this version doesn't know.
    let known = 1 + usize::from(object.contains_key("optional"));
    (object.len() == known).then_some(Field {
        kind,
        required: !optional,
    })
}

fn object(json: &str) -> Result<Map<String, Json>, String> {
    serde_json::from_str(json).map_err(invalid)
}

pub fn invalid(error: serde_json::Error) -> String {
    error.to_string()
}
