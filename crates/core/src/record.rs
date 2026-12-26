use crate::{Error, ErrorCode, document::Originals};
use alloc::{collections::BTreeMap, format, string::String, sync::Arc, vec::Vec};
use core::fmt;

/// A lowercase UUID or, for a record type with a key, the type and the ids its key fields point to:
/// `membership:<project>:<concept>`. Two keys never give the same id: UUIDs and type names contain
/// no colon, and a type's key always has the same fields.
pub type Id = Arc<str>;
/// The name of a record type or a field.
pub type Name = Arc<str>;
pub type Fields = BTreeMap<Name, Value>;

/// The furthest a JavaScript date goes from 1970, in either direction.
pub(crate) const MAX_DATE: u64 = 8_640_000_000_000_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(Arc<str>),
    Number(f64),
    Bool(bool),
    /// An instant, in milliseconds since 1970 UTC.
    Date(i64),
    Ref(Id),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Number,
    Bool,
    Date,
    /// A reference to a record of this type.
    Ref(Name),
}

impl fmt::Display for FieldKind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Text => f.write_str("text"),
            Self::Number => f.write_str("a finite number"),
            Self::Bool => f.write_str("true or false"),
            Self::Date => f.write_str("a date in milliseconds since 1970 UTC"),
            Self::Ref(target) => write!(f, "a reference to a {target}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub kind: FieldKind,
    /// A record is deleted with the target of a required reference; an optional one is cleared.
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordType {
    pub version: u32,
    pub fields: BTreeMap<Name, Field>,
    /// The required references that identify a record: its id derives from them, in this order.
    /// Empty for a type whose records have a UUID.
    pub key: Vec<Name>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub id: Id,
    pub type_name: Name,
    /// The version of the record type these fields follow.
    pub version: u32,
    pub fields: Fields,
    /// If its note was written on two computers that didn't know of each other, what each wrote,
    /// until someone [accepts](crate::Operation::Accept) the one in `fields`. Only the latest ones.
    pub originals: Originals,
}

impl Record {
    pub fn text(&self, field: &str) -> Option<&str> {
        match self.fields.get(field) {
            Some(Value::Text(text)) => Some(text),
            _ => None,
        }
    }

    pub fn reference(&self, field: &str) -> Option<&Id> {
        match self.fields.get(field) {
            Some(Value::Ref(id)) => Some(id),
            _ => None,
        }
    }

    pub(crate) fn references(&self) -> impl Iterator<Item = &Id> {
        self.fields.values().filter_map(|value| match value {
            Value::Ref(id) => Some(id),
            _ => None,
        })
    }
}

impl RecordType {
    /// Checks a plugin's declaration.
    pub(crate) fn check(&self, name: &str) -> Result<(), Error> {
        let valid = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        };
        if !name
            .split_once('.')
            .is_some_and(|(plugin, name)| valid(plugin) && valid(name))
        {
            return Err(Error::new(
                ErrorCode::InvalidRecordType,
                format!(
                    "Record type {name:?} must be named after its plugin, such as review.answer, \
                     in lowercase letters, digits, and hyphens"
                ),
            ));
        }
        for key in &self.key {
            let field = self.fields.get(key);
            if !field.is_some_and(|f| f.required && matches!(f.kind, FieldKind::Ref(_))) {
                return Err(Error::new(
                    ErrorCode::InvalidRecordType,
                    format!("{name}: key field {key} must be declared as a required reference"),
                ));
            }
        }
        Ok(())
    }

    pub fn field(&self, type_name: &str, name: &str) -> Result<&Field, Error> {
        self.fields.get(name).ok_or_else(|| {
            let known: Vec<&str> = self.fields.keys().map(|name| &**name).collect();
            Error::new(
                ErrorCode::UnknownField,
                format!(
                    "{type_name} has no field {name}; it has {}",
                    known.join(", ")
                ),
            )
        })
    }

    pub(crate) fn check_value(
        &self,
        type_name: &str,
        name: &str,
        value: &Value,
    ) -> Result<(), Error> {
        let kind = &self.field(type_name, name)?.kind;
        let valid = match (kind, value) {
            (FieldKind::Text, Value::Text(_))
            | (FieldKind::Bool, Value::Bool(_))
            | (FieldKind::Ref(_), Value::Ref(_)) => true,
            (FieldKind::Number, Value::Number(number)) => number.is_finite(),
            (FieldKind::Date, Value::Date(date)) => date.unsigned_abs() <= MAX_DATE,
            _ => false,
        };
        if valid {
            return Ok(());
        }
        Err(Error::new(
            ErrorCode::InvalidValue,
            format!("{type_name}: {name} must be {kind}"),
        ))
    }

    pub(crate) fn check_fields(&self, type_name: &str, fields: &Fields) -> Result<(), Error> {
        for (name, value) in fields {
            self.check_value(type_name, name, value)?;
        }
        for (name, field) in &self.fields {
            if field.required && !fields.contains_key(name) {
                return Err(Error::new(
                    ErrorCode::MissingField,
                    format!("{type_name} needs {name}: {}", field.kind),
                ));
            }
        }
        Ok(())
    }

    /// The id that the key gives a record with these fields, which may still be invalid; `None` for
    /// a type without a key.
    pub(crate) fn key_id(&self, type_name: &str, fields: &Fields) -> Option<Id> {
        if self.key.is_empty() {
            return None;
        }
        let mut id = String::from(type_name);
        for name in &self.key {
            if let Some(Value::Ref(target)) = fields.get(name) {
                id.push(':');
                id.push_str(target);
            }
        }
        Some(id.into())
    }

    pub(crate) fn check_id(&self, type_name: &str, id: &str, fields: &Fields) -> Result<(), Error> {
        let message = match self.key_id(type_name, fields) {
            Some(key) if *key == *id => return Ok(()),
            Some(key) => format!("The id of this {type_name} derives from its key: use {key}"),
            None if is_uuid(id) => return Ok(()),
            None => format!("{type_name} needs a lowercase UUID as its id, not {id:?}"),
        };
        Err(Error::new(ErrorCode::InvalidId, message))
    }
}

fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => matches!(c, b'0'..=b'9' | b'a'..=b'f'),
        })
}
