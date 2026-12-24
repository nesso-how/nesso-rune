//! What is typed after `nesso` in a terminal, and its answer. `nesso help` describes it.

use crate::{
    Caller, Command, Error, ErrorCode, Plugins, Sources,
    agents::{NAMELESS, caller},
    commands::{commands, expected, find},
    plugins::Manifest,
    storage::Storage,
};
use nesso_core::{ErrorCode as Core, FieldKind, Permissions, nesso_types};
use serde_json::{Map, Number, Value as Json, json};
use std::{fmt::Write, fs, io::Read, path::PathBuf};

/// Who asks for something, and what.
#[derive(Debug, PartialEq)]
struct Request {
    agent: String,
    asked: Asked,
}

#[derive(Debug, PartialEq)]
enum Asked {
    /// With the command to explain, if there is one.
    Help(Vec<String>),
    /// As typed, because only who has the document open knows the parameters of all plugins.
    Command(Vec<String>),
    Script(String),
}

/// Does what these arguments ask, with nobody else having the document open, and gives what to
/// print. `plugins` has none enabled yet, and `files` are those to enable.
pub fn run(
    args: Vec<String>,
    input: impl Read,
    folder: impl FnOnce() -> Result<PathBuf, Error>,
    mut plugins: Plugins,
    files: impl IntoIterator<Item = Sources>,
) -> Result<String, Error> {
    let request = Request::read(args, input)?;
    if let Asked::Help(words) = &request.asked {
        return help(words, files);
    }
    let folder = folder()?;
    // First, so that who has no permission leaves no trace, not even an empty document.
    let caller = caller(&folder, &request.agent)?;
    let mut storage = Storage::open(&folder, plugins.clock, |_| {})?;
    // As in the window, a plugin that can't be enabled doesn't stop the rest.
    for files in files {
        plugins.enable(files, &mut storage).ok();
    }
    let answer = only_reading(caller, |caller| {
        request.answer(caller, &plugins, &mut storage)
    });
    // An answer is true only once its changes are on disk.
    storage.close().map_err(|(_, error)| error)?;
    Ok(answer?.to_string())
}

/// Until the history is on disk: a change would lose its undo step when the document closes.
fn only_reading(
    caller: Caller,
    answer: impl FnOnce(&Caller) -> Result<Json, Error>,
) -> Result<Json, Error> {
    let can_edit = caller.permissions == Permissions::All;
    let reader = Caller {
        permissions: Permissions::Read,
        ..caller
    };
    answer(&reader).map_err(|error| match error.code {
        ErrorCode::Core(Core::PermissionDenied) if can_edit => {
            let message = "With Nesso closed you can only read, because a change couldn't be \
                           undone; ask the person to open Nesso, then try again";
            Error::new(ErrorCode::WindowClosed, message)
        }
        _ => error,
    })
}

/// What to print for an error.
pub fn failure(error: &Error) -> String {
    let (code, message) = (error.code.as_str(), &error.message);
    json!({ "error": { "code": code, "message": message } }).to_string()
}

impl Request {
    /// `input` is read only for a script that is nowhere else.
    fn read(mut args: Vec<String>, mut input: impl Read) -> Result<Self, Error> {
        let mut agent = NAMELESS.into();
        let is_name = |arg: &String| arg == "--as" || arg.starts_with("--as=");
        if let Some(at) = args.iter().position(is_name) {
            agent = match args.remove(at).strip_prefix("--as=") {
                Some(name) => name.into(),
                None if at < args.len() => args.remove(at),
                None => return Err(refuse("--as needs a name, like --as claude")),
            };
        }
        let asked = match args.first().map(String::as_str) {
            Some(_) if args.last().is_some_and(|last| last == "--help") => {
                args.pop();
                Asked::Help(args)
            }
            None => Asked::Help(args),
            Some("help" | "-h") => Asked::Help(args.split_off(1)),
            Some("run") => Asked::Script(match &args[1..] {
                [] => {
                    let mut code = String::new();
                    let read = input.read_to_string(&mut code);
                    read.map_err(|error| refuse(&format!("run: can't read the input: {error}")))?;
                    code
                }
                [flag, code] if flag == "-e" => code.clone(),
                [file] if !file.starts_with('-') => fs::read_to_string(file)
                    .map_err(|error| refuse(&format!("run: can't read {file}: {error}")))?,
                _ => {
                    let problem = "run: pass a file, -e and the code, or the code as input";
                    return Err(refuse(problem));
                }
            }),
            Some(_) => Asked::Command(args),
        };
        Ok(Self { agent, asked })
    }

    fn answer(
        &self,
        caller: &Caller,
        plugins: &Plugins,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        if plugins.has(&self.agent) {
            let message = format!(
                "{:?} is the name of a plugin; choose another with --as",
                self.agent
            );
            return Err(refuse(&message));
        }
        match &self.asked {
            Asked::Script(code) => plugins.run_script(code, caller, storage),
            Asked::Command(words) => {
                let flags = words.iter().position(|word| word.starts_with("--"));
                let (name, flags) = words.split_at(flags.unwrap_or(words.len()));
                let name = name.join(".");
                let command = find(&name, plugins.commands())
                    .map_err(|error| plugins.why_missing(&name).unwrap_or(error))?;
                plugins.run(&command.id, params(&command, flags)?, caller, storage)
            }
            Asked::Help(_) => unreachable!("it needs no document"),
        }
    }
}

/// Reads `--name value`, `--name=value`, and `--name` alone for yes. What isn't right goes on as a
/// text, and the command says what is wrong with it.
fn params(command: &Command, flags: &[String]) -> Result<Json, Error> {
    let mut params = Map::new();
    let mut flags = flags.iter().peekable();
    while let Some(flag) = flags.next() {
        let refuse = |problem| Err(refuse(&format!("{}: {problem}", command.id)));
        let Some(flag) = flag.strip_prefix("--") else {
            let problem = format!("{flag:?} belongs to no parameter; put a text in quotes");
            return refuse(problem);
        };
        let (name, value) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (flag, None),
        };
        let kind = command.params.get(name).map(|field| &field.kind);
        let value = value.or_else(|| flags.next_if(|next| !next.starts_with("--")).cloned());
        let value = match (kind, value) {
            (Some(FieldKind::Bool), None) => json!(true),
            (_, None) => {
                let problem = format!(
                    "--{name} needs a value; if it starts with two hyphens, write --{name}=VALUE"
                );
                return refuse(problem);
            }
            (Some(FieldKind::Bool), Some(value)) if ["true", "false"].contains(&&*value) => {
                json!(value == "true")
            }
            (Some(FieldKind::Number | FieldKind::Date), Some(value)) => value
                .parse::<Number>()
                .map_or_else(|_| json!(value), Json::Number),
            (_, Some(value)) => json!(value),
        };
        if params.insert(name.into(), value).is_some() {
            return refuse(format!("--{name} is there twice; keep one"));
        }
    }
    Ok(params.into())
}

/// With no words, everything; otherwise one command. It needs no document.
fn help(words: &[String], files: impl IntoIterator<Item = Sources>) -> Result<String, Error> {
    let (mut commands, mut types) = (commands(), nesso_types());
    for files in files {
        let manifest = Manifest::of(&files, "en")?;
        commands.extend(manifest.commands);
        types.extend(manifest.types);
    }
    let typed = |command: &Command| command.id.replace('.', " ");
    let mut text = String::new();
    let own = |word: &String| ["help", "run"].contains(&word.as_str());
    if words.first().is_none_or(own) {
        text += include_str!("cli/help.txt");
        text += "\nCommands:\n";
        let width = commands.iter().map(|command| command.id.len()).max();
        for command in &commands {
            let (name, width) = (typed(command), width.unwrap_or_default());
            writeln!(text, "  {name:width$}  {}", command.label).ok();
        }
        text += "\nRecord types, with their fields:\n";
        for (name, declared) in &types {
            let fields = declared.fields.iter().map(|(name, field)| {
                let optional = if field.required { "" } else { ", optional" };
                format!("{name} ({}{optional})", field.kind)
            });
            let fields = fields.collect::<Vec<_>>().join(", ");
            writeln!(text, "  {name}: {fields}").ok();
        }
    } else {
        let command = find(&words.join("."), commands)?;
        writeln!(text, "nesso {}\n{}", typed(&command), command.label).ok();
        for (name, field) in &command.params {
            let optional = if field.required { "" } else { " (optional)" };
            writeln!(text, "  --{name}  {}{optional}", expected(&field.kind)).ok();
        }
    }
    Ok(text.trim_end().into())
}

fn refuse(problem: &str) -> Error {
    Error::new(ErrorCode::InvalidParameter, problem)
}

#[cfg(test)]
mod tests;
