//! Runs the code of plugins in a sandbox, on the thread of the document, which it reaches only
//! while one of its commands runs.

mod manifest;

use crate::{
    Caller, Command, Error, ErrorCode, Transaction,
    commands::{Action, commands, find},
    storage::{
        Storage,
        json::{read_value, write_fields},
    },
};
use manifest::{Manifest, owner};
use nesso_core::{
    Author, Document, ErrorCode as Core, Fields, Name, Operation, Record, RecordType, Value,
};
pub use rune_psychoscript::Sources;
use rune_psychoscript::{Data, ErrorKind, Host, JsResult, Script, ScriptError, ScriptOptions};
use serde_json::{Value as Json, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

const ENTRY: &str = "nesso/entry.js";

/// The plugins that are enabled.
#[derive(Default)]
pub struct Plugins(BTreeMap<Name, Plugin>);

struct Plugin {
    commands: Vec<Command>,
    /// The author and the permissions of what it does.
    caller: Caller,
    script: Script,
    lent: Lent,
}

/// The command that is running, for the script's functions.
type Lent = Rc<RefCell<Option<Transaction>>>;

impl Plugins {
    /// Enables the plugin with these files, `package.json` included; [`Sources::from_dir`] reads
    /// them from a folder. If it can't, the records of the plugin stay as they are.
    pub fn enable(&mut self, files: Sources, storage: &mut Storage) -> Result<(), Error> {
        let refuse = |problem: String| Error::new(ErrorCode::InvalidPlugin, problem);
        let package = files.get("package.json");
        let package = package.ok_or_else(|| refuse("The plugin has no package.json".into()))?;
        let manifest = Manifest::read(package)
            .map_err(|problem| refuse(format!("The plugin's package.json: {problem}")))?;
        let id = manifest.id;
        let refuse = |problem: String| refuse(format!("Plugin {id}: {problem}"));
        if self.0.contains_key(&id) {
            return Err(refuse("another one with this id is already enabled".into()));
        }
        if files.get("init.js").is_none() {
            return Err(refuse("add init.js, the file it starts from".into()));
        }

        let lent = Lent::default();
        let functions = lent.clone();
        let options = ScriptOptions::new()
            .with_ui(false)
            .setup(move |host| register(host, functions.clone()));
        let files = files.with(ENTRY, include_str!("plugins/entry.js"));
        let script = Script::with_options(&id, files.entry(ENTRY), options);
        let (exported, _) = query(&script, "commands", []);
        let exported = exported.map_err(|error| refuse(script.error().unwrap_or(error).message))?;
        let Data::List(exported) = exported else {
            return Err(refuse("init.js must not replace Object.keys".into()));
        };
        let exported: BTreeSet<_> = exported.iter().filter_map(Data::as_str).collect();
        let commands = manifest.commands;
        let declared = commands.iter().map(|command| short(&command.id)).collect();
        if let Some(name) = exported.symmetric_difference(&declared).next() {
            return Err(refuse(format!(
                "commands.{name} must be both in package.json and a function that init.js exports"
            )));
        }

        for (name, declared) in &manifest.types {
            storage.document().check_declaration(name, declared)?;
        }
        for (name, declared) in manifest.types {
            storage.declare(name, declared)?;
        }
        let caller = Caller {
            author: Author::Plugin(id.clone()),
            permissions: manifest.permissions,
            visit: None,
        };
        let plugin = Plugin {
            commands,
            caller,
            script,
            lent,
        };
        self.0.insert(id, plugin);
        Ok(())
    }

    /// Nesso's commands and those of the plugins.
    pub fn commands(&self) -> Vec<Command> {
        let own = self.0.values().flat_map(|plugin| &plugin.commands);
        commands().into_iter().chain(own.cloned()).collect()
    }

    /// Runs one of [`commands`](Self::commands), in full, as one undo step, or not at all.
    pub fn run(
        &self,
        command: &str,
        params: Json,
        caller: &Caller,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        let command = find(command, self.commands())?;
        if !matches!(command.action, Action::Plugin) {
            return storage.run(&command.id, params, caller);
        }
        if caller.author != Author::Person {
            // The plugin's permissions could be wider than the caller's.
            let message = "Only a person can run the commands of plugins; ask them to do it";
            return Err(Error::new(ErrorCode::Core(Core::PermissionDenied), message));
        }
        let text = params.to_string();
        command.read(params, storage.document())?;
        self.0[owner(&command.id)].run(&command.id, text, storage)
    }
}

impl Plugin {
    fn run(&self, command: &str, params: String, storage: &mut Storage) -> Result<Json, Error> {
        let mut stopped = false;
        let result = storage.lend(command, &self.caller, |transaction| {
            self.lent.replace(Some(transaction));
            let args = [Data::from(short(command)), Data::from(params)];
            let answer;
            (answer, stopped) = query(&self.script, "run", args);
            let transaction = self.lent.take();
            let transaction = transaction.expect("the script's functions leave it there");

            let failed = transaction.failed.as_ref();
            let result = match (answer, failed) {
                (Err(error), Some(failed)) if error.message.contains(&failed.message) => {
                    Err((failed.code, error.message))
                }
                (_, Some(failed)) => Err((
                    failed.code,
                    format!(
                        "{}. A command changes nothing if one of its apply or run fails, even if \
                         it catches the error",
                        failed.message
                    ),
                )),
                (Ok(answer), None) => serde_json::from_str(answer.as_str().unwrap_or("null"))
                    .map_err(|error| (ErrorCode::PluginFailed, error.to_string())),
                (Err(error), None) => Err((
                    ErrorCode::PluginFailed,
                    match error.kind {
                        ErrorKind::Timeout => "stopped because it took too long; do less at a time",
                        ErrorKind::Memory => "stopped because it used too much memory",
                        _ => &error.message,
                    }
                    .into(),
                )),
            };
            let result =
                result.map_err(|(code, problem)| Error::new(code, format!("{command}: {problem}")));
            (transaction, result)
        });
        if stopped {
            // It can't run again otherwise. If this fails, the next command tries again.
            self.script.reload(self.script.sources()).ok();
        }
        result
    }
}

/// Calls a function of `entry.js`, and says whether the script was stopped. Code left for later runs
/// after the answer, and can stop it too: then the answer is that error.
fn query<const N: usize>(
    script: &Script,
    name: &str,
    args: [Data; N],
) -> (Result<Data, ScriptError>, bool) {
    let answer = script.query(name, args);
    // `None` if it never started, which the answer already says.
    let alive = script.with_session(|session| session.with_ctx(|_| ()));
    let alive = alive.unwrap_or(Ok(())).map_err(ScriptError::from);
    let stopped = alive.is_err();
    (answer.and_then(|answer| alive.map(|()| answer)), stopped)
}

/// The name of a command without its plugin.
fn short(command: &str) -> &str {
    command.split_once('.').map_or(command, |(_, name)| name)
}

/// Makes `require("nesso")` work.
fn register(host: &mut Host, lent: Lent) -> JsResult<()> {
    let ctx = host.ctx();
    let function = ctx.new_local_fn("call", move |ctx, args| {
        let [name, args, problem] = [0, 1, 2].map(|i| ctx.as_str(args.get(i)).unwrap_or_default());
        call(&lent, &name, &args, &problem)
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
    host.register_module("nesso", module);
    Ok(())
}

/// One of the four functions of a plugin, with its two arguments and its answer as JSON. If
/// `entry.js` found a problem, it only fails, and so does the command unless this was reading.
fn call(lent: &Lent, name: &str, args: &str, problem: &str) -> Result<String, Error> {
    let mut lent = lent.borrow_mut();
    let transaction = lent.as_mut().ok_or_else(|| refuse(problem))?;
    let args = if problem.is_empty() {
        serde_json::from_str(args).map_err(|error| refuse(&error.to_string()))
    } else {
        Err(refuse(problem))
    };
    match name {
        "get" | "list" => read(transaction, name, args?),
        _ => transaction.attempt(|transaction| change(transaction, name, args?)),
    }
}

fn refuse(problem: &str) -> Error {
    Error::new(ErrorCode::InvalidParameter, problem)
}

fn read(
    transaction: &Transaction,
    name: &str,
    [first, second]: [Json; 2],
) -> Result<String, Error> {
    let text = first.as_str().unwrap_or_default();
    let (document, permissions) = (transaction.document(), &transaction.caller.permissions);
    if name == "get" {
        let Some(record) = document.get(text) else {
            return Ok("null".into());
        };
        permissions.check_read(&record.type_name)?;
        return Ok(write(record));
    }
    let declared = document.record_type(text)?;
    permissions.check_read(text)?;
    let filter = match &second {
        Json::Null => Fields::new(),
        filter => fields(filter, declared)?,
    };
    let records = document.list(text, &filter)?;
    let records: Vec<_> = records.iter().map(|record| write(record)).collect();
    Ok(format!("[{}]", records.join(",")))
}

fn change(
    transaction: &mut Transaction,
    name: &str,
    [first, second]: [Json; 2],
) -> Result<String, Error> {
    if name == "run" {
        let params = if second.is_null() { json!({}) } else { second };
        let command = first.as_str().unwrap_or_default();
        return Ok(transaction.run(command, params)?.to_string());
    }
    let list = first.as_array();
    let list = list.ok_or_else(|| refuse("apply needs a list of operations"))?;
    let mut operations = Vec::with_capacity(list.len());
    for json in list {
        operations.push(operation(json, transaction.document(), &operations)?);
    }
    let permissions = &transaction.caller.permissions;
    transaction.changes.apply(operations, permissions)?;
    Ok("null".into())
}

fn write(record: &Record) -> String {
    let (id, type_name) = (json!(*record.id), json!(*record.type_name));
    let fields = write_fields(&record.fields);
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

/// `before` are the operations before it in the same batch.
fn operation(json: &Json, document: &Document, before: &[Operation]) -> Result<Operation, Error> {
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
        return Ok(Operation::Create {
            type_name: type_name.into(),
            id: text("id").map(Into::into),
            fields: fields(given, document.record_type(type_name)?)?,
        });
    }
    if let Some(id) = text("update")
        && has(&["update", "fields"])
    {
        let saved = document.get(id).map(|record| &record.type_name);
        let created = || {
            before.iter().find_map(|operation| match operation {
                Operation::Create {
                    type_name,
                    id: new,
                    fields,
                } => {
                    let declared = document.record_type(type_name).ok()?;
                    let new = new.clone().or_else(|| declared.key_id(type_name, fields));
                    (new.as_deref() == Some(id)).then_some(type_name)
                }
                _ => None,
            })
        };
        let type_name = saved.or_else(created).ok_or_else(|| {
            let message = format!("There is no record {id:?} to update");
            Error::new(ErrorCode::Core(Core::NotFound), message)
        })?;
        return Ok(Operation::Update {
            id: id.into(),
            fields: changes(given, document.record_type(type_name)?)?,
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

#[cfg(test)]
mod tests;
