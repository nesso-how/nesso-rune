//! What the code of a plugin calls: the functions of `require("nesso")`, except those that
//! `entry.js` does alone.

use super::{Asked, MINUTE, Select, manifest::owner};
use crate::{
    Caller, Error, ErrorCode, Transaction,
    commands::relation_type_id,
    storage::json::{read_value, write_declaration, write_fields},
};
use nesso_core::{
    Author, Document, ErrorCode as Core, Fields, Id, Name, Operation, Part, Record, RecordType,
    Value,
};
use rune::TextStyle;
use rune_i18n::{
    CivilDateTime, DateSkeleton, LocaleFormats, RelativeNumeric, RelativeUnit, TimeZone,
};
use rune_psychoscript::{Host, Val};
use serde_json::{Value as Json, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    sync::Arc,
};

/// What the script's functions reach now.
#[derive(Default)]
#[expect(
    clippy::large_enum_variant,
    reason = "there is one for each script, not many together"
)]
pub enum Lent {
    #[default]
    Nothing,
    /// While a command runs.
    Change(Transaction),
    /// While a view is drawn or used.
    Look(Look),
}

pub struct Look {
    pub document: Arc<Document>,
    pub caller: Caller,
    /// None while the view is drawn, which can't ask for anything.
    pub asked: Option<Asked>,
    /// Why something it asked for was refused, even if its code caught the error.
    pub refused: Option<String>,
    pub reads: Reads,
}

#[derive(Default)]
pub struct Reads {
    pub parts: BTreeSet<Part>,
    /// The ids that gave no record, or an error: only whether there is one, and of which type, can
    /// change the answer.
    pub ids: BTreeSet<Id>,
    /// The time, which counts as another one at every minute.
    pub clock: bool,
}

impl Reads {
    /// Which records of a type there are, and these fields of theirs.
    fn add<'a>(&mut self, type_name: &Name, fields: impl IntoIterator<Item = &'a Name>) {
        let fields = fields.into_iter().cloned().map(Some);
        let parts = fields.chain([None]).map(|field| (type_name.clone(), field));
        self.parts.extend(parts);
    }

    pub fn state(&self, document: &Document, now: i64) -> u64 {
        let mut state = DefaultHasher::new();
        if self.clock {
            now.div_euclid(MINUTE).hash(&mut state);
        }
        for part in &self.parts {
            document.revision(part).hash(&mut state);
        }
        for id in &self.ids {
            let record = document.get(id);
            record.map(|record| &record.type_name).hash(&mut state);
        }
        state.finish()
    }
}

/// Makes `require("nesso")` work, and gives what it answers.
pub fn register(
    host: &mut Host,
    lent: Rc<RefCell<Lent>>,
    impersonal: Rc<RefCell<BTreeSet<Name>>>,
    language: &str,
    clock: fn() -> i64,
) -> Val {
    // Dates like those that the window writes by itself.
    let formats = LocaleFormats::new(if language == "en" { "en-GB" } else { language });
    let time = move |name: &str, at: Json, how: Json| match name {
        "now" => Ok(clock().to_string()),
        "date" => date(at, &how, &formats),
        _ => from_now(at, clock(), &formats),
    };
    let ui = host.get_module("@rune/ui").expect("scripts can draw");
    let ctx = host.ctx();
    let function = ctx.new_local_fn("call", move |ctx, args| {
        let running = args.get(3).as_bool() == Some(true);
        let [name, args, problem] = [0, 1, 2].map(|i| ctx.as_str(args.get(i)).unwrap_or_default());
        call(
            &mut lent.borrow_mut(),
            &name,
            &args,
            &problem,
            running,
            &impersonal.borrow(),
            &time,
        )
        .map(|answer| ctx.new_str(&answer))
        .map_err(|error| {
            let thrown = ctx.error(&error.message);
            let code = ctx.new_str(error.code.as_str());
            ctx.obj_set_str(thrown, "code", code);
            thrown
        })
    });
    let module = ctx.new_object(4);
    ctx.obj_set_str(module, "call", function);
    let language = ctx.new_str(language);
    ctx.obj_set_str(module, "language", language);
    ctx.obj_set_str(module, "ui", ui);

    // Plugins do without the elements of Rune, which change with it. TSX tags such as `<row>` are
    // looked up here too.
    let refused = ctx.new_local_fn("refused", |ctx, _| {
        Err(ctx.type_error(
            "Plugins can't use the elements of Rune; use the components of nesso, such as Column",
        ))
    });
    let mut names = Vec::new();
    ctx.obj_for_each(ui, |name, _| names.push(name.to_owned()));
    let none = ctx.new_object(names.len());
    for name in names {
        ctx.obj_set_str(none, &name, refused);
    }
    host.register_module("nesso", module);
    host.register_module("@rune/ui", none);
    module
}

/// One of the functions of a plugin, with its arguments and its answer as JSON. If `entry.js`
/// found a problem in them, it only fails. While a command runs, so does the command, unless this
/// was reading.
fn call(
    lent: &mut Lent,
    name: &str,
    args: &str,
    problem: &str,
    running: bool,
    impersonal: &BTreeSet<Name>,
    time: &dyn Fn(&str, Json, Json) -> Result<String, Error>,
) -> Result<String, Error> {
    let late = "The functions of nesso work only while a command runs or a view is drawn or used, \
                not after it returns";
    let args = || match problem {
        "" => serde_json::from_str(args).map_err(|error| refuse(&error.to_string())),
        problem => Err(refuse(problem)),
    };
    match (lent, name) {
        (Lent::Nothing, _) => Err(refuse(late)),
        // Even reading, when late, fails the command: what follows it would be lost in silence.
        (Lent::Change(transaction), _) if !running => transaction.attempt(|_| Err(refuse(late))),
        (_, "measure") => measure(args()?),
        (lent, "now" | "fromNow" | "date") => {
            if let Lent::Look(look) = lent {
                look.reads.clock |= name != "date";
            }
            let [at, how, _] = args()?;
            time(name, at, how)
        }
        (Lent::Change(transaction), "types") => Ok(types(
            transaction.document(),
            &transaction.caller,
            impersonal,
        )),
        (Lent::Look(look), "types") => Ok(types(&look.document, &look.caller, impersonal)),
        (Lent::Change(transaction), "get" | "list") => {
            let (document, caller) = (transaction.document(), &transaction.caller);
            read(document, caller, name, args()?, &mut Reads::default())
        }
        (Lent::Change(transaction), _) => {
            transaction.attempt(|transaction| change(transaction, name, args()?))
        }
        (Lent::Look(look), "get" | "list") => {
            read(&look.document, &look.caller, name, args()?, &mut look.reads)
        }
        (Lent::Look(look), _) => {
            let answer = args().and_then(|args| look.ask(name, args));
            if let Err(error) = &answer {
                look.refused = Some(error.message.clone());
            }
            answer
        }
    }
}

impl Look {
    fn ask(&mut self, name: &str, [first, second, _]: [Json; 3]) -> Result<String, Error> {
        let Some(asked) = &mut self.asked else {
            let message = format!("{name} can't be used while a view is drawn; use it in an event");
            return Err(refuse(&message));
        };
        match name {
            "run" => {
                let command = first.as_str().unwrap_or_default();
                if self.caller.author != Author::Plugin(owner(command).into()) {
                    return Err(refuse("A view can run only the commands of its plugin"));
                }
                let params = if second.is_null() { json!({}) } else { second };
                asked.commands.push((command.into(), params));
            }
            "select" => {
                let ids = first.as_array().and_then(|ids| {
                    let ids = ids.iter().map(|id| id.as_str().map(str::to_owned));
                    ids.collect::<Option<_>>()
                });
                asked.select = Some(Select {
                    ids: ids.ok_or_else(|| refuse("select needs a list of ids"))?,
                    rename: second["rename"] == true,
                });
            }
            _ => return Err(refuse("An event changes records by running a command")),
        }
        Ok("null".into())
    }
}

/// The width of a line of text, in points.
fn measure([text, look, _]: [Json; 3]) -> Result<String, Error> {
    let text = text
        .as_str()
        .ok_or_else(|| refuse("measure needs a text"))?;
    let size = look["size"].as_f64().unwrap_or(13.0);
    let weight = if look["bold"] == true { 600.0 } else { 400.0 };
    let style = TextStyle::new(size as f32, weight);
    Ok(rune::text::measure(text, &[], style, None).0.to_string())
}

/// How far a date is, like "in 3 days" or "2 hours ago". Never "tomorrow", which depends on the time
/// of the day.
fn from_now(at: Json, now: i64, formats: &LocaleFormats) -> Result<String, Error> {
    const DAY: f64 = 24.0 * 60.0 * 60_000.0;
    // The largest number of each, from which the next one says it better.
    let units = [
        (RelativeUnit::Minute, 60_000.0, 59.0),
        (RelativeUnit::Hour, DAY / 24.0, 23.0),
        (RelativeUnit::Day, DAY, 13.0),
        (RelativeUnit::Week, DAY * 7.0, 8.0),
        (RelativeUnit::Month, DAY * 30.44, 23.0),
        (RelativeUnit::Year, DAY * 365.25, f64::INFINITY),
    ];
    let at = at.as_f64();
    let at = at.ok_or_else(|| refuse("fromNow needs a date, in milliseconds since 1970 UTC"))?;
    let away = at - now as f64;
    let count = |length: f64| (away.abs() / length).round().max(1.0);
    let unit = units
        .iter()
        .find(|(_, length, most)| count(*length) <= *most);
    let (unit, length, _) = unit.expect("there is no limit to the years");
    let count = count(*length).copysign(if away > 0.0 { 1.0 } else { -1.0 });
    let text = formats.relative(count as i64, *unit, RelativeNumeric::Always);
    Ok(json!(text).to_string())
}

/// The day of a date, or one written like "2026-12-25", which is the same in every time zone.
fn date(at: Json, how: &Json, formats: &LocaleFormats) -> Result<String, Error> {
    let day = |day: &str| {
        let start = CivilDateTime::parse_rfc3339(&format!("{day}T00:00:00Z")).ok()?;
        Some((start.to_unix_secs().ok()? * 1000, TimeZone::Utc))
    };
    let instant = || Some((at.as_f64()? as i64, TimeZone::Local));
    let at = at.as_str().map_or_else(instant, day);
    let (at, zone) = at.ok_or_else(|| {
        refuse("date needs a date, in milliseconds since 1970 UTC, or a day like \"2026-12-25\"")
    })?;
    let look = if how["short"] == true {
        DateSkeleton::MMMEd
    } else {
        DateSkeleton::YMMMMEEEEd
    };
    Ok(json!(formats.date(at, look, zone)).to_string())
}

fn refuse(problem: &str) -> Error {
    Error::new(ErrorCode::InvalidParameter, problem)
}

fn read(
    document: &Document,
    caller: &Caller,
    name: &str,
    [first, second, third]: [Json; 3],
    reads: &mut Reads,
) -> Result<String, Error> {
    let text = first.as_str().unwrap_or_default();
    if name == "get" {
        reads.ids.insert(text.into());
        let Some(record) = document.get(text) else {
            return Ok("null".into());
        };
        let type_name = &record.type_name;
        caller.permissions.check_read(type_name)?;
        let wanted = wanted(&second, type_name, document.record_type(type_name)?)?;
        reads.ids.remove(text);
        reads.add(type_name, &wanted);
        return Ok(write(record, &wanted));
    }
    let declared = document.record_type(text)?;
    caller.permissions.check_read(text)?;
    let filter = match &second {
        Json::Null => Fields::new(),
        filter => fields(filter, declared)?,
    };
    let wanted = wanted(&third, text, declared)?;
    let records = document.list(text, &filter)?;
    reads.add(&text.into(), filter.keys().chain(&wanted));
    let records = records.iter().map(|record| write(record, &wanted));
    Ok(format!("[{}]", records.collect::<Vec<_>>().join(",")))
}

/// The declarations this caller can read. If the plugin of one isn't enabled, nobody can say that it
/// isn't personal.
fn types(document: &Document, caller: &Caller, impersonal: &BTreeSet<Name>) -> String {
    let types = document.types();
    let types = types.filter(|(name, _)| caller.permissions.check_read(name).is_ok());
    let types = types.map(|(name, declared)| {
        let (fields, key) = write_declaration(declared);
        let personal = name.contains('.') && !impersonal.contains(name);
        let (name, version) = (json!(**name), declared.version);
        format!(
            r#"{name}:{{"version":{version},"fields":{fields},"key":{key},"personal":{personal}}}"#
        )
    });
    format!("{{{}}}", types.collect::<Vec<_>>().join(","))
}

/// The fields to give of a record: those asked for, or all.
fn wanted(json: &Json, type_name: &str, declared: &RecordType) -> Result<BTreeSet<Name>, Error> {
    if json.is_null() {
        return Ok(declared.fields.keys().cloned().collect());
    }
    let names = json.as_array().and_then(|names| {
        let names = names.iter().map(|name| name.as_str().map(Name::from));
        names.collect::<Option<BTreeSet<_>>>()
    });
    let names =
        names.ok_or_else(|| refuse(r#"The fields to read are a list of names, like ["name"]"#))?;
    for name in &names {
        declared.field(type_name, name)?;
    }
    Ok(names)
}

fn change(
    transaction: &mut Transaction,
    name: &str,
    [first, second, _]: [Json; 3],
) -> Result<String, Error> {
    if name == "run" {
        let params = if second.is_null() { json!({}) } else { second };
        let command = first.as_str().unwrap_or_default();
        return Ok(transaction.run(command, params)?.to_string());
    }
    if name == "select" {
        return Err(refuse("select works only in an event of a view"));
    }
    let list = first.as_array();
    let list = list.ok_or_else(|| refuse("apply needs a list of operations"))?;
    let read = |json| operation(json, transaction.document());
    let operations = list.iter().map(read).collect::<Result<Vec<_>, _>>()?;
    let permissions = &transaction.caller.permissions;
    transaction.changes.apply(operations, permissions)?;
    Ok("null".into())
}

fn write(record: &Record, wanted: &BTreeSet<Name>) -> String {
    let (id, type_name) = (json!(*record.id), json!(*record.type_name));
    let mut fields = record.fields.clone();
    fields.retain(|name, _| wanted.contains(name));
    let fields = write_fields(&fields);
    format!(r#"{{"id":{id},"type":{type_name},"fields":{fields}}}"#)
}

fn fields(json: &Json, declared: &RecordType) -> Result<Fields, Error> {
    let present = |(name, value): (Name, Option<Value>)| match value {
        Some(value) => Ok((name, value)),
        None => Err(invalid(format!("{name} is null; leave it out"))),
    };
    changes(json, declared)?.into_iter().map(present).collect()
}

/// As [`fields`], with `null` to clear one.
fn changes(json: &Json, declared: &RecordType) -> Result<BTreeMap<Name, Option<Value>>, Error> {
    let object = json.as_object();
    let object = object.ok_or_else(|| invalid("pass the fields as an object".into()))?;
    let read = |(name, json): (&String, &Json)| {
        let value = match json {
            Json::Null => None,
            json => Some(read_value(name, json, declared).map_err(invalid)?),
        };
        Ok((name.as_str().into(), value))
    };
    object.iter().map(read).collect()
}

fn invalid(problem: String) -> Error {
    Error::new(ErrorCode::Core(Core::InvalidValue), problem)
}

fn operation(json: &Json, document: &Document) -> Result<Operation, Error> {
    let text = |name: &str| json.get(name).and_then(Json::as_str);
    let has = |names: &[&str]| {
        let mut object = json.as_object().into_iter().flatten();
        object.all(|(name, _)| names.contains(&name.as_str()))
    };
    let given = &json["fields"];
    if let Some(type_name) = text("create")
        && has(&["create", "id", "fields"])
        && json.get("id").is_none_or(Json::is_string)
    {
        let fields = fields(given, document.record_type(type_name)?)?;
        let id = match (text("id"), type_name, fields.get("name")) {
            (None, "relation-type", Some(Value::Text(name))) => {
                Some(relation_type_id(name, document)?)
            }
            (id, ..) => id.map(Into::into),
        };
        return Ok(Operation::Create {
            type_name: type_name.into(),
            id,
            fields,
        });
    }
    if let Some(id) = text("update")
        && has(&["update", "fields"])
    {
        let record = document.get(id).ok_or_else(|| {
            let message = format!(
                "There is no record {id:?} to update; if this apply creates it, put all its \
                 fields there"
            );
            Error::new(ErrorCode::Core(Core::NotFound), message)
        })?;
        return Ok(Operation::Update {
            id: id.into(),
            fields: changes(given, document.record_type(&record.type_name)?)?,
        });
    }
    if let Some(id) = text("delete")
        && has(&["delete"])
    {
        return Ok(Operation::Delete { id: id.into() });
    }
    let message = "An operation is { create: type, id, fields }, { update: id, fields }, or \
                   { delete: id }";
    Err(Error::new(ErrorCode::InvalidParameter, message))
}
