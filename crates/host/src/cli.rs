//! What is typed after `nesso` in a terminal, and its answer. `nesso help` describes it.

pub mod link;
mod plugin;
mod socket;

pub use crate::agents::{Access, NAMELESS, agents, allow};
pub use crate::plugins::Candidate;
pub use plugin::{Trial, Tried};
pub use socket::{AboutFolder, Answer, Screen, Waiting, listen};

use crate::{
    Caller, Command, Error, ErrorCode, Plugins, Sources,
    agents::{access, caller, no_permission, read_only},
    commands::{Returns, commands, expected, find},
    plugins::{Agreed, Manifest, file, read_file},
    settings::{Choices, plugins as chosen_plugins},
    storage::{Storage, when_free},
};
use nesso_core::{ErrorCode as Core, FieldKind, Permissions, nesso_types};
use serde_json::{Map, Number, Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    fs,
    io::Read,
    path::PathBuf,
};

const ONLY_WINDOW: &str = "Only the window can draw its picture; ask the person to choose it from \
                           the \"…\" menu at the top of the window";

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
    /// What the person has open and selected.
    Window,
    /// What to do for who writes one. It needs no document.
    Plugin(Vec<String>),
    /// Loads the plugin in this folder, a full path, in the open window.
    Load(String),
    /// Forgets the plugin with this id, that was in a folder.
    Stop(String),
}

/// Does what these arguments ask, in the open window or here if there isn't one, and gives what to
/// print. `plugins` has none enabled yet, `files` are those to enable, and `themes` come with the
/// program too. `try_scene` runs a scene of a plugin.
pub fn run(
    args: Vec<String>,
    input: impl Read,
    folder: impl FnOnce() -> Result<PathBuf, Error>,
    plugins: Plugins,
    files: impl IntoIterator<Item = Sources>,
    themes: impl IntoIterator<Item = Sources>,
    try_scene: plugin::TryScene,
) -> Answer {
    let answer = answer(args, input, folder, plugins, files, themes, try_scene);
    answer.unwrap_or_else(|error| Err(failure(&error)))
}

/// Who can answer.
enum Answers {
    Window(Answer),
    /// Nobody else has the document open.
    Us(Caller, Box<Storage>),
}

fn answer(
    args: Vec<String>,
    input: impl Read,
    folder: impl FnOnce() -> Result<PathBuf, Error>,
    mut plugins: Plugins,
    files: impl IntoIterator<Item = Sources>,
    themes: impl IntoIterator<Item = Sources>,
    try_scene: plugin::TryScene,
) -> Result<Answer, Error> {
    let mut request = Request::read(args, input)?;
    match &request.asked {
        Asked::Help(words) => {
            // Without a folder, or without knowing, none is off.
            let chosen = folder().and_then(|folder| chosen_plugins(&folder));
            let chosen = chosen.unwrap_or_default();
            let files = files.into_iter().chain(own_files(&in_folders(&chosen)));
            return help(words, files, &chosen.off).map(Ok);
        }
        // Before the folder of the document is even known.
        Asked::Plugin(words) => return plugin::answer(words, files, themes, try_scene),
        _ => {}
    }
    let files: Vec<_> = files.into_iter().collect();
    let folder = folder()?;
    // What is wrong with them matters only if the document is opened here.
    let chosen = chosen_plugins(&folder);
    let in_folders = in_folders(chosen.as_ref().unwrap_or(&Choices::default()));
    let own = own_files(&in_folders);
    let saves = request.open_file(files.iter().chain(&own))?;
    // A file is printed as it is, and not as JSON.
    let print = |answer: String| {
        let json = saves.then(|| serde_json::from_str::<Json>(&answer).ok());
        let contents = json.flatten();
        let contents = contents.as_ref().and_then(file);
        contents.map_or(answer.clone(), |(_, contents)| contents.into())
    };
    // The window can open or close at any time, and another command can be running.
    let answers = when_free(|| {
        if let Some(answer) = socket::ask(&folder, &request)? {
            return Ok(Answers::Window(answer));
        }
        // First, so that who has no permission leaves no trace, not even an empty document.
        let access = access(&folder, &request.agent)?;
        let access = access.ok_or_else(|| no_permission(&request.agent))?;
        if request.asked == Asked::Window {
            let message = "Nesso is closed, so nothing is on screen; see nesso project list, or \
                           ask the person to open Nesso";
            return Err(Error::new(ErrorCode::WindowClosed, message));
        }
        plugins
            .off
            .clone_from(&chosen.as_ref().map_err(Error::clone)?.off);
        let storage = Storage::open(&folder, plugins.clock, |_| {})?;
        Ok(Answers::Us(
            caller(&request.agent, access),
            Box::new(storage),
        ))
    })?;
    let (caller, mut storage) = match answers {
        Answers::Window(answer) => return Ok(answer.map(print)),
        Answers::Us(caller, storage) => (caller, *storage),
    };
    // As in the window, a plugin that can't be enabled doesn't stop the rest.
    for files in files {
        plugins.enable(files, &mut storage).ok();
    }
    for (id, agreed, files) in in_folders {
        plugins.load(&id, &agreed, files, &mut storage).ok();
    }
    let answer = request.check_agent(&plugins).and_then(|()| {
        only_reading(caller, |caller| {
            request.answer(caller, &plugins, &mut storage)
        })
    });
    // An answer is true only once its changes are on disk.
    storage.close().map_err(|(_, error)| error)?;
    Ok(Ok(print(answer?.to_string())))
}

/// A plugin in a folder: its id, what the person agreed to, and its files.
type InFolder = (String, Agreed, Result<Sources, Error>);

fn in_folders(chosen: &Choices) -> Vec<InFolder> {
    let folders = chosen.folders.iter();
    let read = |(id, agreed): (&String, &Agreed)| (id.clone(), agreed.clone(), agreed.read());
    folders.map(read).collect()
}

/// Of those that would be enabled.
fn own_files(plugins: &[InFolder]) -> Vec<Sources> {
    let files = plugins.iter().filter_map(|(id, agreed, files)| {
        let files = files.as_ref().ok()?;
        agreed.check(id, files, "en").ok().map(|_| files.clone())
    });
    files.collect()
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
    answer(&reader).map_err(|error| {
        if !can_edit || !denied(&error) {
            return error;
        }
        let message = "With Nesso closed you can only read, because a change couldn't be undone; \
                       ask the person to open Nesso, then try again";
        Error::new(ErrorCode::WindowClosed, message)
    })
}

/// For lack of a permission.
fn denied(error: &Error) -> bool {
    error.code == ErrorCode::Core(Core::PermissionDenied)
}

/// What to print for an option that nobody knows, which would otherwise open the window.
pub fn unknown_option(option: &str) -> String {
    let problem = format!("{option} isn't an option of nesso; see nesso help");
    failure(&refuse(&problem))
}

/// What to print for an error.
fn failure(error: &Error) -> String {
    let (code, message) = (error.code.as_str(), &error.message);
    json!({ "error": { "code": code, "message": message } }).to_string()
}

impl Request {
    /// `input` is read only for a script that is nowhere else.
    fn read(args: Vec<String>, mut input: impl Read) -> Result<Self, Error> {
        let (mut agent, mut code, mut words) = (None, None, Vec::new());
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if agent.is_none() && arg == "--as" {
                let name = args.next();
                agent = Some(
                    name.ok_or_else(|| refuse("--as needs the name of the program you run in"))?,
                );
            } else if agent.is_none() && arg.starts_with("--as=") {
                agent = Some(arg["--as=".len()..].into());
            } else if code.is_none() && arg == "-e" && words == ["run"] && args.len() > 0 {
                // Apart from the rest, because it can look like a flag.
                code = args.next();
            } else {
                words.push(arg);
            }
        }
        let asked = match words.first().map(String::as_str) {
            Some(_) if words.last().is_some_and(|last| last == "--help") => {
                words.pop();
                Asked::Help(words)
            }
            None => Asked::Help(words),
            Some("help" | "-h") => Asked::Help(words.split_off(1)),
            Some("run") => Asked::Script(match (code, &words[1..]) {
                (Some(code), []) => code,
                (None, []) => {
                    let mut code = String::new();
                    let read = input.read_to_string(&mut code);
                    read.map_err(|error| refuse(&format!("run: can't read the input: {error}")))?;
                    code
                }
                (None, [file]) if !file.starts_with('-') => fs::read_to_string(file)
                    .map_err(|error| refuse(&format!("run: can't read {file}: {error}")))?,
                _ => {
                    let problem = "run: pass a file, -e and the code, or the code as input; see nesso help run";
                    return Err(refuse(problem));
                }
            }),
            Some("window") if words.len() == 1 => Asked::Window,
            Some("window") => return Err(refuse("window takes nothing else; see nesso help")),
            Some("plugin") if words.get(1).is_some_and(|word| word == "dev") => match &words[2..] {
                [stop, id] if stop == "--stop" => Asked::Stop(id.clone()),
                [folder] if !folder.starts_with('-') => Asked::Load(plugin::full_path(folder)?),
                _ => {
                    let problem = "plugin dev takes FOLDER, or --stop ID; see nesso help plugin";
                    return Err(refuse(problem));
                }
            },
            Some("plugin") => Asked::Plugin(words.split_off(1)),
            Some(_) => Asked::Command(words),
        };
        let agent = agent.unwrap_or_else(|| NAMELESS.into());
        Ok(Self { agent, asked })
    }

    /// If the command takes a file, puts its text in place of its path: the window can be in
    /// another folder, and reads nothing for an agent. Says whether the answer is a file.
    fn open_file<'a>(
        &mut self,
        plugins: impl IntoIterator<Item = &'a Sources>,
    ) -> Result<bool, Error> {
        let Asked::Command(words) = &mut self.asked else {
            return Ok(false);
        };
        let name = split(words).0;
        let manifests = plugins
            .into_iter()
            .filter_map(|it| Manifest::of(it, "en").ok());
        let mut commands = manifests.flat_map(|manifest| manifest.commands);
        let Some(command) = commands.find(|command| command.id == name) else {
            return Ok(false);
        };
        if let Some((param, _)) = command.dialogs.opens {
            let flag = format!("--{param}");
            let is_path = |word: &String| !word.starts_with("--");
            if let Some(i) = words.iter().position(|word| *word == flag)
                && words.get(i + 1).is_some_and(is_path)
            {
                words[i] = format!("{flag}={}", words.remove(i + 1));
            }
            for word in words {
                if let Some(path) = word.strip_prefix(&format!("{flag}=")) {
                    *word = format!("{flag}={}", read_file(path.as_ref())?);
                }
            }
        }
        Ok(command.dialogs.returns.is_some())
    }

    /// The arguments that [`read`](Self::read) gives this for, without files or an input.
    fn args(&self) -> Vec<String> {
        let mut args = vec!["--as".to_owned(), self.agent.clone()];
        match &self.asked {
            Asked::Script(code) => args.extend(["run".into(), "-e".into(), code.clone()]),
            Asked::Command(words) => args.extend(words.iter().cloned()),
            Asked::Window => args.push("window".into()),
            Asked::Load(folder) => args.extend(["plugin", "dev", folder].map(str::to_owned)),
            Asked::Stop(id) => args.extend(["plugin", "dev", "--stop", id].map(str::to_owned)),
            Asked::Help(_) | Asked::Plugin(_) => unreachable!("it needs no document"),
        }
        args
    }

    /// Only who has the document open knows the plugins.
    fn check_agent(&self, plugins: &Plugins) -> Result<(), Error> {
        if !plugins.has(&self.agent) {
            return Ok(());
        }
        let message = format!(
            "{:?} is the name of a plugin; choose another with --as",
            self.agent
        );
        Err(refuse(&message))
    }

    fn answer(
        &self,
        caller: &Caller,
        plugins: &Plugins,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        self.run(caller, plugins, storage).map_err(|error| {
            // For who can edit it is about a plugin.
            if caller.permissions == Permissions::Read && denied(&error) {
                return read_only(&self.agent);
            }
            error
        })
    }

    fn run(
        &self,
        caller: &Caller,
        plugins: &Plugins,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        match &self.asked {
            Asked::Script(code) => plugins.run_script(code, caller, storage),
            Asked::Command(words) => {
                let (name, flags) = split(words);
                let command = find(&name, plugins.commands())
                    .map_err(|error| plugins.why_missing(&name).unwrap_or(error))?;
                if command.dialogs.returns == Some(Returns::Picture) {
                    return Err(refuse(&format!("{}: {ONLY_WINDOW}", command.id)));
                }
                plugins.run(&command.id, params(&command, flags)?, caller, storage)
            }
            // The window does it by itself for who can edit.
            Asked::Load(_) | Asked::Stop(_) => {
                caller.permissions.check_all()?;
                Err(refuse("Only the window loads a plugin from a folder"))
            }
            Asked::Help(_) | Asked::Plugin(_) | Asked::Window => {
                unreachable!("it needs no document")
            }
        }
    }
}

/// The id of a command, and its parameters.
fn split(words: &[String]) -> (String, &[String]) {
    let flags = words.iter().position(|word| word.starts_with("--"));
    let (name, flags) = words.split_at(flags.unwrap_or(words.len()));
    (name.join("."), flags)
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

/// Of everything in short, of scripts with all that an agent needs, or of some commands, without
/// the plugins that are off. It needs no document.
fn help(
    words: &[String],
    files: impl IntoIterator<Item = Sources>,
    off: &BTreeSet<String>,
) -> Result<String, Error> {
    let (mut commands, mut types) = (commands(), nesso_types());
    for files in files {
        let manifest = Manifest::of(&files, "en")?;
        if off.contains(&*manifest.id) {
            continue;
        }
        commands.extend(manifest.commands);
        types.extend(manifest.types);
    }
    let mut text = String::new();
    let first = words.first().map_or("help", String::as_str);
    if ["help", "window"].contains(&first) {
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (group, action) in commands.iter().filter_map(|it| it.id.rsplit_once('.')) {
            groups.entry(group).or_default().push(action);
        }
        let width = groups.keys().map(|group| group.len()).max();
        let width = width.unwrap_or_default();
        for (group, actions) in groups {
            writeln!(text, "  {group:width$}  {}", actions.join(", ")).ok();
        }
        text = format!(include_str!("cli/help.txt"), commands = text);
    } else if first == "run" {
        text += include_str!("cli/help-run.txt");
        for (name, declared) in &types {
            let fields = declared.fields.iter().map(|(name, field)| {
                let optional = if field.required { "" } else { ", optional" };
                format!("{name} ({}{optional})", field.kind)
            });
            let fields = fields.collect::<Vec<_>>().join(", ");
            writeln!(text, "  {name}: {fields}").ok();
        }
    } else if first == "plugin" {
        text += include_str!("cli/help-plugin.txt");
    } else {
        let id = words.join(".");
        // `nesso help concept` explains all of them.
        let group = format!("{id}.");
        let (mut asked, others): (Vec<_>, Vec<_>) = commands
            .into_iter()
            .partition(|it| it.id.starts_with(&group));
        if asked.is_empty() {
            asked.push(find(&id, others)?);
        }
        for command in asked {
            let typed = command.id.replace('.', " ");
            writeln!(text, "nesso {typed}\n{}", command.label).ok();
            for (name, field) in &command.params {
                let optional = if field.required { "" } else { " (optional)" };
                let expected = match &command.dialogs.opens {
                    Some((file, extensions)) if file == name => {
                        format!("the path of a file: {}", extensions.join(", "))
                    }
                    _ => expected(&field.kind),
                };
                writeln!(text, "  --{name}  {expected}{optional}").ok();
            }
            text += match command.dialogs.returns {
                None => "",
                Some(Returns::File) => "Prints a file.",
                Some(Returns::Picture) => ONLY_WINDOW,
            };
            text = format!("{}\n\n", text.trim_end());
        }
    }
    Ok(text.trim_end().into())
}

fn refuse(problem: &str) -> Error {
    Error::new(ErrorCode::InvalidParameter, problem)
}

#[cfg(test)]
mod tests;
