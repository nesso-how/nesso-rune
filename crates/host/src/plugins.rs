//! Runs the code of plugins in a sandbox, on the thread of the document, which it reaches only
//! while one of its commands runs, or one of its views or sections is drawn or used.

mod folder;
mod functions;
mod manifest;
mod scenes;
mod theme;

use crate::{
    Caller, Command, Error, ErrorCode, Transaction,
    commands::{Action, Dialogs, Returns, commands, find},
    storage::Storage,
};
pub use folder::{Agreed, Candidate};
pub(crate) use folder::{has_id, is_line, read as read_folder};
use functions::{Lent, Look, Reads, register};
pub use manifest::ICONS;
use manifest::owner;
pub(crate) use manifest::{Manifest, is_plain};
use nesso_core::{Author, Name, RecordType};
use rune::{El, Tx};
pub use rune_psychoscript::Sources;
use rune_psychoscript::psychoscript::{CompileOptions, CompiledModule, Runtime};
use rune_psychoscript::{Data, ErrorKind, HostCtx, LogLevel, Script, ScriptError, ScriptOptions};
pub(crate) use scenes::SCENES;
pub use scenes::Scene;
use serde_json::{Value as Json, json};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    path::Path,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
pub use theme::Theme;

const ENTRY: &str = "nesso/entry.js";

/// The name of a script in its undo step and in its errors, like the command of the CLI.
const SCRIPT: &str = "run";

/// How what Rune itself logs begins, when a script starts again after a failure.
const RESTARTING: [&str; 2] = ["reloaded in ", "saveHotState: "];

const MINUTE: i64 = 60_000;

/// What a script can use.
#[derive(Clone, Copy)]
struct Limits {
    /// How long it can run at a time.
    time: Duration,
    /// In bytes.
    memory: usize,
}

const LIMITS: Limits = Limits {
    time: Duration::from_millis(250),
    memory: 64 << 20,
};

/// For a command that takes or gives a file.
const FILE_LIMITS: Limits = Limits {
    time: Duration::from_secs(5),
    memory: 256 << 20,
};

/// The plugins that are enabled.
pub struct Plugins {
    enabled: BTreeMap<Name, Plugin>,
    /// Why others couldn't be.
    refused: BTreeMap<Name, Error>,
    /// The ids of those to leave off.
    pub off: BTreeSet<String>,
    /// All of them, in the order they were given, also those that are off or couldn't be enabled.
    pub about: Vec<About>,
    /// The record types that aren't about the person, also of those that are off.
    impersonal: Rc<RefCell<BTreeSet<Name>>>,
    options: ScriptOptions,
    around: Around,
    language: &'static str,
    pub(crate) clock: fn() -> i64,
    /// [`FILE_LIMITS`], except in tests.
    file_limits: Limits,
}

/// How a person knows a plugin.
pub struct About {
    pub id: String,
    pub label: String,
    /// What it does.
    pub description: Option<String>,
    /// One of [`ICONS`].
    pub icon: Option<&'static str>,
    /// Whether it is in a folder that the person agreed to, and didn't come with the program.
    pub in_folder: bool,
}

/// What the window does with an event of a plugin: from its own state, it calls
/// [`Plugins::event`] with the name of the plugin and the function that runs the event.
pub type Around = fn(&str, &mut dyn Any, Option<&mut Tx>, &mut dyn FnMut(Option<&mut Tx>));

struct Plugin {
    commands: Vec<Command>,
    views: Vec<View>,
    sections: Vec<Section>,
    /// The permissions of what it does, and the author when a person starts it.
    caller: Caller,
    script: Script,
    /// Another each time one starts, so what Rune keeps of one is never shown for the next.
    start: u64,
    lent: Rc<RefCell<Lent>>,
    /// By view or section.
    seen: RefCell<BTreeMap<String, Seen>>,
    /// The last error in its log.
    logged: Rc<RefCell<Option<String>>>,
    /// Why these views and sections aren't shown, until [`Plugins::retry`].
    problems: RefCell<BTreeMap<String, String>>,
    restarts: Cell<usize>,
}

/// A way to see a project, drawn by a plugin.
#[derive(Clone)]
pub struct View {
    /// With its plugin, like `maps.views.map`.
    pub id: String,
    pub label: String,
}

/// A block about what is selected, drawn by a plugin like a view.
#[derive(Clone)]
pub struct Section {
    /// With its plugin, like `maps.sections.style`.
    pub id: String,
    pub label: String,
    /// The type of the records it is about.
    pub record_type: Name,
    /// The id of the only view it goes with, if there is one.
    pub view: Option<String>,
    /// Whether it can be about more than one record.
    pub several: bool,
}

/// What a view or a section is drawn for.
#[derive(Default)]
pub struct Context<'a> {
    pub project: Option<&'a str>,
    pub selection: &'a [String],
    /// The concepts cut from the project.
    pub cut: &'a [String],
    /// For a picture of it, and not for the screen.
    pub picture: bool,
}

/// What a view has read since its plugin was enabled. It never shrinks: a drawing kept from before,
/// or a part of one, can rest on something that the last one didn't read.
#[derive(Default)]
struct Seen {
    reads: Reads,
    /// The state of those when it was last asked for.
    state: u64,
    /// Grows when that changes.
    version: u64,
}

/// What an event of a view asks for. It is done after the event, because the script can't run a
/// command while it is running: first the commands, with [`Plugins::run_all`], and then, if they
/// weren't refused, the selection.
#[derive(Debug, Default, PartialEq)]
pub struct Asked {
    /// Each with its parameters.
    pub commands: Vec<(String, Json)>,
    pub select: Option<Select>,
}

#[derive(Debug, PartialEq)]
pub struct Select {
    /// Without any, the project.
    pub ids: Vec<String>,
    /// Puts the cursor in the name of the record.
    pub rename: bool,
}

impl Plugins {
    /// `options` say how views look and what they can be made of. `language`, like `en`, is that of
    /// the texts of the plugins, as long as they are enabled. `clock` gives the milliseconds since
    /// 1970 UTC.
    pub fn new(
        options: ScriptOptions,
        around: Around,
        language: &'static str,
        clock: fn() -> i64,
    ) -> Self {
        Self {
            enabled: BTreeMap::new(),
            refused: BTreeMap::new(),
            off: BTreeSet::new(),
            about: Vec::new(),
            impersonal: Rc::default(),
            options,
            around,
            language,
            clock,
            file_limits: FILE_LIMITS,
        }
    }

    /// Enables the plugin with these files, `package.json` included. If it can't, the records of
    /// the plugin stay as they are. One of those to leave [`off`](Self::off) runs no code, but its
    /// types are declared, so that its records can still be exported and imported.
    pub fn enable(&mut self, files: Sources, storage: &mut Storage) -> Result<(), Error> {
        let manifest = Manifest::of(&files, self.language)?;
        let id = manifest.id.clone();
        self.about.push(About {
            id: id.to_string(),
            label: manifest.label.clone(),
            description: manifest.description.clone(),
            icon: manifest.icon,
            in_folder: false,
        });
        if self.off.contains(&*id) {
            // If they can't replace those of its records, that matters only once it is on.
            drop(self.declare(manifest.types, &manifest.personal, storage));
            return Ok(());
        }
        let result = self.enable_as(manifest, files, storage);
        if let Err(error) = &result {
            self.refused.insert(id, error.clone());
        }
        result
    }

    /// The same for the one that the person agreed to with this id, given what was read of its
    /// folder. If a version of it is running, this one takes its place, or changes nothing if it
    /// can't be enabled.
    pub fn load(
        &mut self,
        id: &str,
        agreed: &Agreed,
        files: Result<Sources, Error>,
        storage: &mut Storage,
    ) -> Result<(), Error> {
        let place = self.about.iter().position(|plugin| plugin.id == id);
        if place.is_some_and(|place| !self.about[place].in_folder) {
            let problem = format!("Nesso already has a plugin called {id}, so it isn't enabled");
            return Err(Error::new(ErrorCode::InvalidPlugin, problem));
        }
        let found = files.and_then(|files| Ok((agreed.check(id, &files, self.language)?, files)));
        let mut about = About {
            id: id.into(),
            label: id.into(),
            description: None,
            icon: None,
            in_folder: true,
        };
        if let Ok((manifest, _)) = &found {
            about.label.clone_from(&manifest.label);
            about.description.clone_from(&manifest.description);
            about.icon = manifest.icon;
        }
        let impersonal = self.impersonal.borrow().clone();
        let before = self.enabled.remove(id);
        let result = found.and_then(|(manifest, files)| {
            if self.off.contains(id) {
                drop(self.declare(manifest.types, &manifest.personal, storage));
                return Ok(());
            }
            self.enable_as(manifest, files, storage)
        });
        let result = result.map_err(|error| in_words(error, id));
        if let (Err(error), Some(before)) = (&result, before) {
            self.enabled.insert(id.into(), before);
            self.impersonal.replace(impersonal);
            let message = format!(
                "{}. The version from before is still running in Nesso",
                error.message
            );
            return Err(Error {
                message,
                ..error.clone()
            });
        }
        match &result {
            Ok(()) => drop(self.refused.remove(id)),
            Err(error) => drop(self.refused.insert(id.into(), error.clone())),
        }
        match place {
            Some(place) => self.about[place] = about,
            None => self.about.push(about),
        }
        result
    }

    fn enable_as(
        &mut self,
        manifest: Manifest,
        files: Sources,
        storage: &mut Storage,
    ) -> Result<(), Error> {
        let id = manifest.id;
        let refuse = |problem: String| {
            Error::new(ErrorCode::InvalidPlugin, format!("Plugin {id}: {problem}"))
        };
        if self.enabled.contains_key(&id) {
            return Err(refuse("another one with this id is already enabled".into()));
        }
        if manifest.theme.is_some() {
            let problem = "a theme is only data, so it isn't enabled; choose it in the settings";
            return Err(refuse(problem.into()));
        }
        let init = files.entry_path().to_owned();
        if files.get(&init).is_none() {
            let problem = "add init.tsx or init.js, the file it starts from";
            return Err(refuse(problem.into()));
        }

        let caller = Caller {
            author: Author::Plugin(id.clone()),
            permissions: manifest.permissions,
            visit: None,
        };
        let mut plugin = self.start(&id, files, caller, None, LIMITS);
        let exported = plugin.exported().map_err(refuse)?;
        let (commands, views, sections) = (manifest.commands, manifest.views, manifest.sections);
        let declared = commands
            .iter()
            .map(|it| format!("commands.{}", short(&it.id)));
        let declared = declared.chain(views.iter().map(|it| short(&it.id).to_owned()));
        let declared = declared.chain(sections.iter().map(|it| short(&it.id).to_owned()));
        let declared = declared.collect();
        if let Some(name) = exported.symmetric_difference(&declared).next() {
            return Err(refuse(format!(
                "{name} must be both in package.json and a function that {init} exports"
            )));
        }

        self.declare(manifest.types, &manifest.personal, storage)?;
        (plugin.commands, plugin.views, plugin.sections) = (commands, views, sections);
        self.enabled.insert(id, plugin);
        Ok(())
    }

    /// All of them, or none. Which are personal is known in any case.
    fn declare(
        &self,
        types: BTreeMap<Name, RecordType>,
        personal: &BTreeSet<Name>,
        storage: &mut Storage,
    ) -> Result<(), Error> {
        let mut all = self.impersonal.borrow_mut();
        // The version from before can have said otherwise.
        all.retain(|name| !personal.contains(name));
        let impersonal = types.keys().filter(|name| !personal.contains(*name));
        all.extend(impersonal.cloned());
        drop(all);
        storage.finish_arriving();
        for (name, declared) in &types {
            storage.document().check_declaration(name, declared)?;
        }
        for (name, declared) in types {
            storage.declare(name, declared)?;
        }
        Ok(())
    }

    /// Runs the code in these files. If there is a `program`, they find it in `require("program")`,
    /// and it finds `nesso` without a `require`.
    fn start(
        &self,
        name: &Name,
        files: Sources,
        caller: Caller,
        program: Option<CompiledModule>,
        limits: Limits,
    ) -> Plugin {
        static STARTS: AtomicU64 = AtomicU64::new(0);
        let lent = Rc::<RefCell<Lent>>::default();
        let logged = Rc::<RefCell<Option<String>>>::default();
        let (functions, log) = (lent.clone(), logged.clone());
        let impersonal = self.impersonal.clone();
        let (around, of) = (self.around, name.clone());
        let (language, clock) = (self.language, self.clock);
        let options = self.options.clone();
        let options = options
            .time_limit(limits.time)
            .memory_limit(limits.memory)
            .setup(move |host| {
                let nesso = register(host, functions.clone(), impersonal.clone(), language, clock);
                if let Some(program) = program.clone() {
                    let ctx = host.ctx();
                    let run =
                        ctx.new_local_fn("program", move |ctx, _| ctx.eval_compiled(&program));
                    host.register_module("program", run);
                    host.global("nesso", nesso);
                }
                Ok(())
            })
            .around(move |state, tx, run| around(&of, state, tx, run))
            .on_log(move |level, message| {
                if level == LogLevel::Error {
                    log.replace(Some(message.into()));
                } else if !RESTARTING.iter().any(|start| message.starts_with(start)) {
                    // For who writes the plugin.
                    writeln!(io::stderr(), "{message}").ok();
                }
            });
        let files = files.with(ENTRY, include_str!("plugins/entry.js"));
        Plugin {
            commands: Vec::new(),
            views: Vec::new(),
            sections: Vec::new(),
            caller,
            script: Script::with_options(name, files.entry(ENTRY), options),
            start: STARTS.fetch_add(1, Ordering::Relaxed),
            lent,
            seen: RefCell::default(),
            logged,
            problems: RefCell::default(),
            restarts: Cell::default(),
        }
    }

    /// Runs a script, JavaScript or TypeScript, as one undo step, or not at all. It has the functions
    /// of plugins in `nesso`, and the limits of their commands. The answer is what it returns or, as
    /// in a console, the value of its last expression.
    pub fn run_script(
        &self,
        code: &str,
        caller: &Caller,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        let failed = |problem| Error::new(ErrorCode::ScriptFailed, format!("{SCRIPT}: {problem}"));
        let options = CompileOptions::new().typescript(true);
        let program = Runtime::make().compile_module_with(code, SCRIPT, &options);
        let program = program.map_err(|error| failed(ScriptError::from(error).message))?;
        let files = Sources::single(r#"exports.commands = { run: require("program") }"#);
        let mut script = self.start(&SCRIPT.into(), files, caller.clone(), Some(program), LIMITS);
        script.commands.push(function(SCRIPT));
        let commands = vec![(SCRIPT.into(), json!({}))];
        let answer = self.run_in(&script, commands, &caller.author, storage);
        answer.map_err(|error| match error.code {
            ErrorCode::PluginFailed => Error::new(ErrorCode::ScriptFailed, error.message),
            _ => error,
        })
    }

    /// Whether a plugin has this id, also if it isn't enabled.
    pub(crate) fn has(&self, id: &str) -> bool {
        self.about.iter().any(|plugin| plugin.id == id)
    }

    /// Why the plugin of this command isn't enabled, if that is why the command is missing.
    pub(crate) fn why_missing(&self, command: &str) -> Option<Error> {
        let id = owner(command);
        if self.has(id) && self.off.contains(id) {
            return Some(is_off(id));
        }
        let mut error = self.refused.get(id)?.clone();
        error.message = format!(
            "The plugin {id} couldn't be enabled, so its commands are missing; tell the person why: {}",
            error.message
        );
        Some(error)
    }

    /// Nesso's commands and those of the plugins.
    pub fn commands(&self) -> Vec<Command> {
        let own = self.own_commands().cloned();
        commands().into_iter().chain(own).collect()
    }

    /// Those of the plugins alone.
    pub fn own_commands(&self) -> impl Iterator<Item = &Command> {
        self.enabled.values().flat_map(|plugin| &plugin.commands)
    }

    /// Runs one of [`commands`](Self::commands), in full, as one undo step, or not at all.
    pub fn run(
        &self,
        command: &str,
        params: Json,
        caller: &Caller,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        let found = find(command, self.commands())?;
        if !matches!(found.action, Action::Plugin) {
            return storage.run(command, params, caller);
        }
        let commands = vec![(command.into(), params)];
        self.run_all(owner(command), commands, caller, storage)
    }

    /// The same for one or more commands of this plugin, all as one undo step. Each sees what the
    /// ones before it did. The answer is that of the last. They have the plugin's permissions, so
    /// only who can edit everything can run them. The author is the plugin for a person, and the
    /// agent for an agent.
    pub fn run_all(
        &self,
        plugin: &str,
        commands: Vec<(String, Json)>,
        caller: &Caller,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        // The plugin's permissions could be wider than the caller's.
        caller.permissions.check_all()?;
        let plugin = &self.enabled[plugin];
        let author = match &caller.author {
            Author::Person => &plugin.caller.author,
            author => author,
        };
        self.run_in(plugin, commands, author, storage)
    }

    /// One undo step, with this author and the name of the first command.
    fn run_in(
        &self,
        plugin: &Plugin,
        commands: Vec<(String, Json)>,
        author: &Author,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        let mut stopped = false;
        let name = commands
            .first()
            .map_or("", |(command, _)| command)
            .to_owned();
        let caller = Caller {
            author: author.clone(),
            ..plugin.caller.clone()
        };
        let result = storage.lend(&name, &caller, |mut transaction| {
            let mut result = Ok(Json::Null);
            for (command, params) in commands {
                if plugin
                    .dialogs(&command)
                    .is_some_and(|it| it.returns == Some(Returns::File) || it.opens.is_some())
                {
                    let copy = self.copy(plugin);
                    (transaction, result, _) = copy.run_one(&command, params, transaction);
                } else {
                    (transaction, result, stopped) = plugin.run_one(&command, params, transaction);
                }
                if result.is_err() {
                    break;
                }
            }
            (transaction, result)
        });
        if stopped {
            plugin.restart();
        }
        result
    }

    /// The plugin started again, for one command with a file. The limits are of a whole script, so
    /// this way what else the plugin does can't have the wider ones.
    fn copy(&self, plugin: &Plugin) -> Plugin {
        let (name, files) = (plugin.script.name().into(), plugin.script.sources());
        let mut copy = self.start(&name, files, plugin.caller.clone(), None, self.file_limits);
        copy.commands.clone_from(&plugin.commands);
        copy
    }

    pub fn views(&self) -> impl Iterator<Item = &View> {
        self.enabled.values().flat_map(|plugin| &plugin.views)
    }

    pub fn sections(&self) -> impl Iterator<Item = &Section> {
        self.enabled.values().flat_map(|plugin| &plugin.sections)
    }

    /// Draws one of [`views`](Self::views) or [`sections`](Self::sections), or gives it as it was
    /// if nothing that it read has changed, except for a picture. The error says why it has stopped,
    /// until [`retry`](Self::retry); one that fails only for a picture stays on screen.
    pub fn draw<S: 'static>(
        &self,
        id: &str,
        context: &Context,
        dark: bool,
        storage: &Storage,
    ) -> Result<El, String> {
        let plugin = &self.enabled[owner(id)];
        if let Some(problem) = plugin.problems.borrow().get(id) {
            return Err(problem.clone());
        }
        let fail = |problem: String| {
            plugin.restart();
            if !context.picture {
                let mut problems = plugin.problems.borrow_mut();
                problems.insert(id.into(), problem.clone());
            }
            problem
        };
        let Context {
            project,
            selection,
            cut,
            picture,
        } = context;
        let context =
            json!({ "project": project, "selection": selection, "cut": cut, "picture": picture });
        let context = context.to_string();
        let mut seen = plugin.seen.borrow_mut();
        let seen = seen.entry(id.into()).or_default();
        let now = (self.clock)();
        if seen.reads.state(storage.document(), now) != seen.state {
            seen.version += 1;
        }
        let mut version = DefaultHasher::new();
        (plugin.start, plugin.script.version()).hash(&mut version);
        (&context, seen.version).hash(&mut version);
        let draw = plugin.script.module().and_then(|module| {
            let draw = plugin.script.with_ctx(|ctx| module.get_fn(ctx, "draw"));
            draw.flatten()
        });
        let Some(draw) = draw else {
            return Err(fail("its code doesn't start".into()));
        };
        let (el, look) = plugin.look(storage, None, || {
            let (version, script) = (version.finish(), &plugin.script);
            let args = |ctx: &mut HostCtx| vec![ctx.new_str(short(id)), ctx.new_str(&context)];
            if *picture {
                script.try_render_fn_with::<S>(dark, &draw, args)
            } else {
                script.render_fn_with::<S>(id, version, dark, &draw, args)
            }
        });
        // Nothing, if it wasn't drawn.
        seen.reads.parts.extend(look.reads.parts);
        seen.reads.ids.extend(look.reads.ids);
        seen.reads.clock |= look.reads.clock;
        seen.state = seen.reads.state(storage.document(), now);
        el.map(|el| el.unwrap_or_else(rune::el))
            .map_err(|error| fail(error.message))
    }

    /// Has everything drawn again, because the colors of the theme have changed.
    pub fn redraw(&self) {
        for plugin in self.enabled.values() {
            for seen in plugin.seen.borrow_mut().values_mut() {
                seen.version += 1;
            }
        }
    }

    /// When what is drawn has to be drawn again even if nothing happens, because it shows the time.
    pub fn next_draw(&self) -> Option<i64> {
        let mut plugins = self.enabled.values();
        let shows_time = |plugin: &Plugin| plugin.seen.borrow().values().any(|it| it.reads.clock);
        let next = ((self.clock)().div_euclid(MINUTE) + 1) * MINUTE;
        plugins.any(shows_time).then_some(next)
    }

    /// Runs an event of a view or a section of this plugin, and returns what it asks for, or why
    /// it failed. Nothing stops then: which of them it came from isn't known. A plugin turned off
    /// after it was drawn asks for nothing.
    pub fn event(
        &self,
        plugin: &str,
        storage: &Storage,
        run: impl FnOnce(),
    ) -> Result<Asked, String> {
        let Some(plugin) = self.enabled.get(plugin) else {
            return Ok(Asked::default());
        };
        plugin.logged.take();
        let ((), look) = plugin.look(storage, Some(Asked::default()), run);
        let asked = look.asked.unwrap_or_default();
        // They could hold the window for seconds each, and what they return would be lost.
        let mut names = asked.commands.iter().map(|(command, _)| command);
        let with_file = names.find(|command| {
            let dialogs = plugin.dialogs(command);
            dialogs.is_some_and(|it| it.returns.is_some() || it.opens.is_some())
        });
        let with_file = with_file.map(|command| {
            format!(
                "{command} takes or returns a file, so an event can't run it; run one without a file"
            )
        });
        // Rune only logs the error of an event, so one written by the plugin counts too.
        if let Some(problem) = plugin.logged.take().or(look.refused).or(with_file) {
            plugin.restart();
            return Err(problem);
        }
        Ok(asked)
    }

    /// How many times a script has started again after a failure, losing its variables.
    pub fn restarts(&self) -> usize {
        self.enabled.values().map(|it| it.restarts.get()).sum()
    }

    /// Whether this view or section has stopped.
    pub fn is_stopped(&self, id: &str) -> bool {
        self.enabled[owner(id)].problems.borrow().contains_key(id)
    }

    /// Shows again a view or a section that stopped.
    pub fn retry(&self, id: &str) {
        if let Some(plugin) = self.enabled.get(owner(id)) {
            plugin.problems.borrow_mut().remove(id);
        }
    }
}

impl Plugin {
    /// The functions that its first file exports, each like `commands.rate`.
    fn exported(&self) -> Result<BTreeSet<String>, String> {
        let (exported, _) = query(&self.script, "exported", []);
        let exported = exported.map_err(|error| self.script.error().unwrap_or(error).message)?;
        let Data::List(exported) = exported else {
            return Err("its code must not replace Object.keys".into());
        };
        let exported = exported.iter().filter_map(Data::as_str);
        Ok(exported.map(str::to_owned).collect())
    }

    /// Lends the document to the script while this runs.
    fn look<T>(
        &self,
        storage: &Storage,
        asked: Option<Asked>,
        run: impl FnOnce() -> T,
    ) -> (T, Look) {
        self.lent.replace(Lent::Look(Look {
            document: storage.share(),
            caller: self.caller.clone(),
            asked,
            refused: None,
            reads: Reads::default(),
        }));
        let answer = run();
        let Lent::Look(look) = self.lent.take() else {
            unreachable!("the script's functions leave it there");
        };
        (answer, look)
    }

    /// Of this command of the plugin.
    fn dialogs(&self, command: &str) -> Option<&Dialogs> {
        let own = self.commands.iter().find(|own| own.id == command);
        own.map(|own| &own.dialogs)
    }

    /// After a failure the script may not run otherwise, and its variables can be wrong. If this
    /// fails, what needs the script next says so.
    fn restart(&self) {
        self.script.reload(self.script.sources()).ok();
        self.restarts.update(|times| times + 1);
    }

    /// Also says whether the script was stopped.
    fn run_one(
        &self,
        command: &str,
        params: Json,
        transaction: Transaction,
    ) -> (Transaction, Result<Json, Error>, bool) {
        let text = params.to_string();
        let found = find(command, self.commands.clone());
        let returns = found.as_ref().ok().and_then(|it| it.dialogs.returns);
        if let Err(error) = found.and_then(|found| found.read(params, transaction.document())) {
            return (transaction, Err(error), false);
        }
        self.lent.replace(Lent::Change(transaction));
        let args = [Data::from(short(command)), Data::from(text)];
        let (answer, stopped) = query(&self.script, "run", args);
        let Lent::Change(transaction) = self.lent.take() else {
            unreachable!("the script's functions leave it there");
        };

        let failed = transaction.failed.as_ref();
        let result = match (answer, failed) {
            (Err(error), Some(failed)) if error.message.contains(&failed.message) => {
                Err((failed.code, error.message))
            }
            (_, Some(failed)) => Err((
                failed.code,
                format!(
                    "{}. A command changes nothing if one of its apply or run fails, even if it \
                     catches the error",
                    failed.message
                ),
            )),
            (Ok(answer), None) => serde_json::from_str(answer.as_str().unwrap_or("null"))
                .map_err(|error| error.to_string())
                .and_then(|answer| match returns {
                    Some(Returns::File) if file(&answer).is_none() => {
                        Err("it must return a file, as { name, contents }".into())
                    }
                    Some(Returns::Picture) if file_name(&answer).is_none() => {
                        Err("it must return the name of a picture, as { name }".into())
                    }
                    _ => Ok(answer),
                })
                .map_err(|problem| (ErrorCode::PluginFailed, problem)),
            // In the plugin or in `entry.js`, which writes the file once more as JSON.
            (Err(error), None)
                if returns == Some(Returns::File)
                    && error.message.contains("Invalid string length") =>
            {
                Err((
                    ErrorCode::FileTooLong,
                    "there is too much for one file; choose less, such as a single project, or a \
                 smaller one"
                        .into(),
                ))
            }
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
        let result = result.map_err(|(code, problem): (_, String)| {
            // Without where it is in the code.
            let reason = problem.lines().next().unwrap_or_default();
            let reason = reason.strip_prefix("Error: ").unwrap_or(reason);
            Error::because(code, reason, |_| format!("{command}: {problem}"))
        });
        (transaction, result, stopped)
    }
}

/// To who needs the plugin with this id.
pub(crate) fn is_off(id: &str) -> Error {
    let why = "is off; ask the person to turn it on in Nesso's settings, in Plugins";
    Error::new(ErrorCode::PluginOff, format!("The plugin {id} {why}"))
}

/// For who writes the plugin with this id, which has records of its last format: while that changes
/// they are often only a try, but they are the person's.
fn in_words(error: Error, id: &str) -> Error {
    if error.code != ErrorCode::Core(nesso_core::ErrorCode::RecordTypeInUse) {
        return error;
    }
    let reason = error.message;
    Error::because(error.code, reason, |reason| {
        format!(
            "{reason}. Tell the person in the chat which records of {id} would be lost, and ask \
             whether you can delete them. Only if they agree, delete them with nesso run, as in \
             nesso.apply(nesso.list(\"{id}.TYPE\").map((it) => ({{ delete: it.id }}))), then \
             load it again. They can undo that until the new version loads"
        )
    })
}

/// One without parameters, for a script or a scene.
pub(crate) fn function(name: &str) -> Command {
    Command {
        id: name.into(),
        label: name.into(),
        params: BTreeMap::new(),
        dialogs: Dialogs::default(),
        action: Action::Plugin,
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

/// The text of a file for a command. The script holds it twice, in its parameters and by itself, so
/// a larger one would leave it too little of [`FILE_LIMITS`] to work with.
pub fn read_file(path: &Path) -> Result<String, Error> {
    const MOST: u64 = 64 << 20;
    let mut text = String::new();
    let read = fs::File::open(path)
        .and_then(|file| file.take(MOST).read_to_string(&mut text))
        .and_then(|size| match size as u64 == MOST {
            true => Err(io::ErrorKind::FileTooLarge.into()),
            false => Ok(text),
        });
    read.map_err(|error| {
        let write = |reason: &str| format!("Can't read {}: {reason}", path.display());
        Error::because(ErrorCode::InvalidParameter, error, write)
    })
}

/// The name and the contents of the file that a command returned.
pub fn file(answer: &Json) -> Option<(&str, &str)> {
    file_name(answer).zip(answer.get("contents")?.as_str())
}

/// The name of the file or of the picture that a command returned, as the plugin wrote it.
pub fn file_name(answer: &Json) -> Option<&str> {
    answer.get("name")?.as_str()
}

/// The id of a command, a view, or a section without its plugin.
fn short(command: &str) -> &str {
    command.split_once('.').map_or(command, |(_, name)| name)
}

#[cfg(test)]
mod tests;
