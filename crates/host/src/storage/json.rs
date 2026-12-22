//! Records and declarations as JSON. A plugin's manifest declares fields in the same form.

use nesso_core::{Field, FieldKind, Fields, Name, RecordType, Value};
use serde_json::{Map, Value as Json, json};

pub fn write_fields(fields: &Fields) -> String {
    let json = |value: &Value| match value {
        Value::Text(text) => json!(**text),
        Value::Number(number) => json!(number),
        Value::Bool(value) => json!(value),
        Value::Date(date) => json!(date),
        Value::Ref(id) => json!({ "@id": **id }),
    };
    let fields = fields
        .iter()
        .map(|(name, value)| (name.to_string(), json(value)));
    Json::Object(fields.collect()).to_string()
}

pub fn read_fields(json: &str, declared: &RecordType) -> Result<Fields, String> {
    let read = |(name, json): (String, Json)| {
        let value = read_value(&name, &json, declared)?;
        Ok((name.into(), value))
    };
    object(json)?.into_iter().map(read).collect()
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
    let key: Vec<String> = serde_json::from_str(key).map_err(|error| error.to_string())?;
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
    serde_json::from_str(json).map_err(|error| error.to_string())
}
