//! Runs the code of plugins in a sandbox, on the thread of the document, which it reaches only
//! while one of its commands runs, or one of its views or sections is drawn or used.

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
    Author, Document, ErrorCode as Core, Fields, Id, Name, Operation, Part, Record, RecordType,
    Value,
};
use rune::{El, TextStyle, Tx};
use rune_i18n::{LocaleFormats, RelativeNumeric, RelativeUnit};
pub use rune_psychoscript::Sources;
use rune_psychoscript::{
    Data, ErrorKind, Host, JsResult, LogLevel, Script, ScriptError, ScriptOptions,
};
use serde_json::{Value as Json, json};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
    sync::Arc,
};

const ENTRY: &str = "nesso/entry.js";

const MINUTE: i64 = 60_000;

/// The plugins that are enabled.
pub struct Plugins {
    enabled: BTreeMap<Name, Plugin>,
    options: ScriptOptions,
    around: Around,
    language: &'static str,
    clock: fn() -> i64,
}

/// What the window does with an event of a plugin: from its own state, it calls
/// [`Plugins::event`] with the name of the plugin and the function that runs the event.
pub type Around = fn(&str, &mut dyn Any, Option<&mut Tx>, &mut dyn FnMut(Option<&mut Tx>));

struct Plugin {
    commands: Vec<Command>,
    views: Vec<View>,
    sections: Vec<Section>,
    /// The author and the permissions of what it does.
    caller: Caller,
    script: Script,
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

/// What the script's functions reach now.
#[derive(Default)]
enum Lent {
    #[default]
    Nothing,
    /// While a command runs.
    Change(Transaction),
    /// While a view is drawn or used.
    Look(Look),
}

struct Look {
    document: Arc<Document>,
    caller: Caller,
    /// None while the view is drawn, which can't ask for anything.
    asked: Option<Asked>,
    /// Why something it asked for was refused, even if its code caught the error.
    refused: Option<String>,
    reads: Reads,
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

#[derive(Default)]
struct Reads {
    parts: BTreeSet<Part>,
    /// The ids that gave no record, or an error: only whether there is one, and of which type, can
    /// change the answer.
    ids: BTreeSet<Id>,
    /// The time, which counts as another one at every minute.
    clock: bool,
}

impl Reads {
    /// Which records of a type there are, and these fields of theirs.
    fn add<'a>(&mut self, type_name: &Name, fields: impl IntoIterator<Item = &'a Name>) {
        let fields = fields.into_iter().cloned().map(Some);
        let parts = fields.chain([None]).map(|field| (type_name.clone(), field));
        self.parts.extend(parts);
    }

    fn state(&self, document: &Document, now: i64) -> u64 {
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
            options,
            around,
            language,
            clock,
        }
    }

    /// Enables the plugin with these files, `package.json` included; [`Sources::from_dir`] reads
    /// them from a folder. If it can't, the records of the plugin stay as they are.
    pub fn enable(&mut self, files: Sources, storage: &mut Storage) -> Result<(), Error> {
        let refuse = |problem: String| Error::new(ErrorCode::InvalidPlugin, problem);
        let package = files.get("package.json");
        let package = package.ok_or_else(|| refuse("The plugin has no package.json".into()))?;
        let manifest = Manifest::read(package, self.language)
            .map_err(|problem| refuse(format!("The plugin's package.json: {problem}")))?;
        let id = manifest.id;
        let refuse = |problem: String| refuse(format!("Plugin {id}: {problem}"));
        if self.enabled.contains_key(&id) {
            return Err(refuse("another one with this id is already enabled".into()));
        }
        let init = files.entry_path().to_owned();
        if files.get(&init).is_none() {
            let problem = "add init.tsx or init.js, the file it starts from";
            return Err(refuse(problem.into()));
        }

        let lent = Rc::<RefCell<Lent>>::default();
        let logged = Rc::<RefCell<Option<String>>>::default();
        let (functions, log) = (lent.clone(), logged.clone());
        let (around, name) = (self.around, id.clone());
        let (language, clock) = (self.language, self.clock);
        let options = self.options.clone();
        let options = options
            .setup(move |host| register(host, functions.clone(), language, clock))
            .around(move |state, tx, run| around(&name, state, tx, run))
            .on_log(move |level, message| {
                if level == LogLevel::Error {
                    log.replace(Some(message.into()));
                }
            });
        let files = files.with(ENTRY, include_str!("plugins/entry.js"));
        let script = Script::with_options(&id, files.entry(ENTRY), options);
        let (exported, _) = query(&script, "exported", []);
        let exported = exported.map_err(|error| refuse(script.error().unwrap_or(error).message))?;
        let Data::List(exported) = exported else {
            return Err(refuse(format!("{init} must not replace Object.keys")));
        };
        let exported: BTreeSet<_> = exported.iter().filter_map(Data::as_str).collect();
        let (commands, views, sections) = (manifest.commands, manifest.views, manifest.sections);
        let declared = commands.iter().map(|command| &command.id);
        let declared: Vec<_> = declared
            .map(|id| format!("commands.{}", short(id)))
            .collect();
        let declared = declared.iter().map(String::as_str);
        let declared = declared.chain(views.iter().map(|view| short(&view.id)));
        let declared = declared.chain(sections.iter().map(|section| short(&section.id)));
        let declared = declared.collect();
        if let Some(name) = exported.symmetric_difference(&declared).next() {
            return Err(refuse(format!(
                "{name} must be both in package.json and a function that {init} exports"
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
            views,
            sections,
            caller,
            script,
            lent,
            seen: RefCell::default(),
            logged,
            problems: RefCell::default(),
            restarts: Cell::default(),
        };
        self.enabled.insert(id, plugin);
        Ok(())
    }

    /// Nesso's commands and those of the plugins.
    pub fn commands(&self) -> Vec<Command> {
        let own = self.enabled.values().flat_map(|plugin| &plugin.commands);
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
        let found = find(command, self.commands())?;
        if !matches!(found.action, Action::Plugin) {
            return storage.run(command, params, caller);
        }
        let commands = vec![(command.into(), params)];
        self.run_all(owner(command), commands, caller, storage)
    }

    /// The same for one or more commands of this plugin, all as one undo step. Each sees what the
    /// ones before it did. The answer is that of the last.
    pub fn run_all(
        &self,
        plugin: &str,
        commands: Vec<(String, Json)>,
        caller: &Caller,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        if caller.author != Author::Person {
            // The plugin's permissions could be wider than the caller's.
            let message = "Only a person can run the commands of plugins; ask them to do it";
            return Err(Error::new(ErrorCode::Core(Core::PermissionDenied), message));
        }
        self.enabled[plugin].run(commands, storage)
    }

    pub fn views(&self) -> impl Iterator<Item = &View> {
        self.enabled.values().flat_map(|plugin| &plugin.views)
    }

    pub fn sections(&self) -> impl Iterator<Item = &Section> {
        self.enabled.values().flat_map(|plugin| &plugin.sections)
    }

    /// Draws one of [`views`](Self::views) or [`sections`](Self::sections), or gives it as it was
    /// if nothing that it read has changed. `cut` are the concepts cut from the project. The error
    /// says why it has stopped, until [`retry`](Self::retry).
    pub fn draw<S: 'static>(
        &self,
        id: &str,
        project: Option<&str>,
        selection: &[String],
        cut: &[String],
        dark: bool,
        storage: &Storage,
    ) -> Result<El, String> {
        let plugin = &self.enabled[owner(id)];
        if let Some(problem) = plugin.problems.borrow().get(id) {
            return Err(problem.clone());
        }
        let fail = |problem: String| {
            plugin.restart();
            let mut problems = plugin.problems.borrow_mut();
            problems.insert(id.into(), problem.clone());
            problem
        };
        let context = json!({ "project": project, "selection": selection, "cut": cut }).to_string();
        let mut seen = plugin.seen.borrow_mut();
        let seen = seen.entry(id.into()).or_default();
        let now = (self.clock)();
        if seen.reads.state(storage.document(), now) != seen.state {
            seen.version += 1;
        }
        let mut version = DefaultHasher::new();
        (plugin.script.version(), &context, seen.version).hash(&mut version);
        let draw = plugin.script.module().and_then(|module| {
            let draw = plugin.script.with_ctx(|ctx| module.get_fn(ctx, "draw"));
            draw.flatten()
        });
        let Some(draw) = draw else {
            return Err(fail("its code doesn't start".into()));
        };
        let (el, look) = plugin.look(storage, None, || {
            let version = version.finish();
            let script = &plugin.script;
            script.render_fn_with::<S>(id, version, dark, &draw, |ctx| {
                vec![ctx.new_str(short(id)), ctx.new_str(&context)]
            })
        });
        // Nothing, if it wasn't drawn.
        seen.reads.parts.extend(look.reads.parts);
        seen.reads.ids.extend(look.reads.ids);
        seen.reads.clock |= look.reads.clock;
        seen.state = seen.reads.state(storage.document(), now);
        el.map(|el| el.unwrap_or_else(rune::el))
            .map_err(|error| fail(error.message))
    }

    /// When what is drawn has to be drawn again even if nothing happens, because it shows the time.
    pub fn next_draw(&self) -> Option<i64> {
        let mut plugins = self.enabled.values();
        let shows_time = |plugin: &Plugin| plugin.seen.borrow().values().any(|it| it.reads.clock);
        let next = ((self.clock)().div_euclid(MINUTE) + 1) * MINUTE;
        plugins.any(shows_time).then_some(next)
    }

    /// Runs an event of a view or a section of this plugin, and returns what it asks for, or why
    /// it failed. Nothing stops then: which of them it came from isn't known.
    pub fn event(
        &self,
        plugin: &str,
        storage: &Storage,
        run: impl FnOnce(),
    ) -> Result<Asked, String> {
        let plugin = &self.enabled[plugin];
        plugin.logged.take();
        let ((), look) = plugin.look(storage, Some(Asked::default()), run);
        // Rune only logs the error of an event, so one written by the plugin counts too.
        if let Some(problem) = plugin.logged.take().or(look.refused) {
            plugin.restart();
            return Err(problem);
        }
        Ok(look.asked.unwrap_or_default())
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
        self.enabled[owner(id)].problems.borrow_mut().remove(id);
    }
}

impl Plugin {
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

    /// After a failure the script may not run otherwise, and its variables can be wrong. If this
    /// fails, what needs the script next says so.
    fn restart(&self) {
        self.script.reload(self.script.sources()).ok();
        self.restarts.update(|times| times + 1);
    }

    /// One undo step, with the name of the first command.
    fn run(&self, commands: Vec<(String, Json)>, storage: &mut Storage) -> Result<Json, Error> {
        let mut stopped = false;
        let name = commands
            .first()
            .map_or("", |(command, _)| command)
            .to_owned();
        let result = storage.lend(&name, &self.caller, |mut transaction| {
            let mut result = Ok(Json::Null);
            for (command, params) in commands {
                (transaction, result, stopped) = self.run_one(&command, params, transaction);
                if result.is_err() {
                    break;
                }
            }
            (transaction, result)
        });
        if stopped {
            self.restart();
        }
        result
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
        (transaction, result, stopped)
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

/// The id of a command, a view, or a section without its plugin.
fn short(command: &str) -> &str {
    command.split_once('.').map_or(command, |(_, name)| name)
}

/// Makes `require("nesso")` work.
fn register(
    host: &mut Host,
    lent: Rc<RefCell<Lent>>,
    language: &str,
    clock: fn() -> i64,
) -> JsResult<()> {
    let formats = LocaleFormats::new(language);
    let time = move |name: &str, at: Json| match name {
        "now" => Ok(clock().to_string()),
        _ => from_now(at, clock(), &formats),
    };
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
    host.register_module("nesso", module);
    Ok(())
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
    time: &dyn Fn(&str, Json) -> Result<String, Error>,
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
        (lent, "now" | "fromNow") => {
            if let Lent::Look(look) = lent {
                look.reads.clock = true;
            }
            let [at, ..] = args()?;
            time(name, at)
        }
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
        return Ok(Operation::Create {
            type_name: type_name.into(),
            id: text("id").map(Into::into),
            fields: fields(given, document.record_type(type_name)?)?,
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

#[cfg(test)]
mod tests;
