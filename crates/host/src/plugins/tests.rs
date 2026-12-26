use super::*;
use crate::commands::tests::{agent, editor};
use crate::person;
use crate::storage::tests::{Folder, content, id};
use nesso_core::{ErrorCode as Core, Fields, Record, Value};
use rune::{Tx, el};
use rune_psychoscript::HostNode;
use std::sync::Arc;

mod files;
mod folder;
mod scripts;
mod views;

thread_local! {
    static NOW: Cell<i64> = const { Cell::new(0) };
}

/// Counts how many times a concept was studied. It can read concepts and write projects.
fn manifest() -> Json {
    json!({
        "id": "tally",
        "api": "0.1",
        "label": "Tally",
        "types": {
            "count": {
                "version": 1,
                "key": ["concept"],
                "fields": {
                    "concept": { "ref": "concept" },
                    "times": "number",
                    "last": { "type": "date", "optional": true }
                }
            }
        },
        "read": ["concept"],
        "write": ["project"]
    })
}

const COUNT: &str = r#"
    const state = { runs: 0 };
    const nesso = require("nesso");
    const ref = (id) => ({ "@id": id });
    const count = ({ concept, by = 1, at }) => {
      const [found] = nesso.list("tally.count", { concept: ref(concept) });
      const times = (found?.fields.times ?? 0) + by;
      nesso.apply([found
        ? { update: found.id, fields: { times, last: at } }
        : { create: "tally.count", fields: { concept: ref(concept), times, last: at } }]);
      return nesso.get(`tally.count:${concept}`);
    };
"#;

struct Nesso {
    storage: Storage,
    plugins: Plugins,
    folder: Folder,
    /// What the last event of a view asked for, or why it failed.
    asked: Result<Asked, String>,
}

fn plugins(language: &'static str) -> Plugins {
    let around: Around = |plugin, nesso, _, run| {
        let nesso = nesso.downcast_mut::<Nesso>().unwrap();
        let plugins = &nesso.plugins;
        nesso.asked = plugins.event(plugin, &nesso.storage, || run(None));
    };
    // The one component that the tests need.
    let button = HostNode::new("Button", |args| {
        let press = args.press_later("onPress").ok_or("no onPress")?;
        let on_press = move |nesso: &mut Nesso, tx: &mut Tx| {
            press.run(nesso, tx, Vec::new());
        };
        Ok(el().size(100.0, 100.0).on_press(on_press))
    });
    let options = ScriptOptions::new().node(button);
    Plugins::new(options, around, language, || NOW.get())
}

fn package(nesso: &Json) -> String {
    json!({ "name": "nesso-plugin-tally", "nesso": nesso }).to_string()
}

impl Nesso {
    /// The document in this folder, without plugins.
    fn open(folder: Folder) -> Self {
        Self {
            storage: folder.open().unwrap(),
            plugins: plugins("en"),
            folder,
            asked: Ok(Asked::default()),
        }
    }

    fn new() -> Self {
        let mut nesso = Self::open(Folder::new());
        let params = json!({ "id": *id('a'), "name": "Memory" });
        nesso
            .storage
            .run("concept.create", params, &person())
            .unwrap();
        nesso
    }

    /// With one command, `test`, whose body is this code.
    fn with(body: &str) -> Self {
        let mut nesso = Self::new();
        nesso.enable(json!({ "test": { "label": "Test" } }), body);
        nesso
    }

    fn enable(&mut self, commands: Json, test: &str) {
        let mut manifest = manifest();
        manifest["commands"] = commands;
        let code =
            format!("{COUNT} module.exports = {{ commands: {{ test: (p) => {{ {test} }} }} }};");
        self.add(&manifest, &code).unwrap();
    }

    fn add(&mut self, manifest: &Json, code: &str) -> Result<(), Error> {
        let files = Sources::single(code).with("package.json", package(manifest));
        self.plugins.enable(files, &mut self.storage)
    }

    fn run(&mut self, command: &str, params: Json) -> Result<Json, Error> {
        self.plugins
            .run(command, params, &person(), &mut self.storage)
    }

    /// Runs `test`, which must fail and leave everything as it was.
    fn refused(&mut self) -> Error {
        let before = self.records();
        let error = self.run("tally.test", json!({})).unwrap_err();
        assert_eq!(self.records(), before);
        let step = self.storage.document().next_undo().unwrap();
        assert_eq!(&*step.command, "concept.create");
        error
    }

    fn records(&self) -> Vec<Arc<Record>> {
        let document = self.storage.document();
        let counts = document.list("tally.count", &Fields::new());
        let counts = counts.unwrap_or_default().into_iter();
        content(document).0.into_iter().chain(counts).collect()
    }
}

#[test]
fn a_command_reads_and_writes_as_its_plugin() {
    let mut nesso = Nesso::new();
    let commands = json!({
        "test": {
            "label": "Count a study",
            "params": {
                "concept": { "ref": "concept" },
                "by": { "type": "number", "optional": true },
                "at": { "type": "date", "optional": true }
            }
        }
    });
    nesso.enable(commands, "return count(p)");
    let listed = nesso.plugins.commands().pop().unwrap();
    assert_eq!(
        (&*listed.id, &*listed.label),
        ("tally.test", "Count a study")
    );

    let concept = &*id('a');
    nesso
        .run("tally.test", json!({ "concept": concept }))
        .unwrap();
    let params = json!({ "concept": concept, "by": 1.5, "at": 1_797_930_900_000_i64 });
    let record = nesso.run("tally.test", params).unwrap();
    let expected = json!({
        "id": format!("tally.count:{concept}"),
        "type": "tally.count",
        "fields": { "concept": { "@id": concept }, "times": 2.5, "last": 1_797_930_900_000_i64 }
    });
    assert_eq!(record, expected);

    // A person can undo it, and sees whose it was.
    let step = json!({ "command": "tally.test", "author": { "plugin": "tally" } });
    assert_eq!(nesso.run("history.undo", json!({})), Ok(step));
    let count = nesso
        .storage
        .document()
        .get(&format!("tally.count:{concept}"));
    assert_eq!(count.unwrap().fields["times"], Value::Number(1.0));

    for (params, problem) in [
        (
            json!({}),
            "tally.test: add concept: the id of an existing concept",
        ),
        (
            json!({ "concept": "x" }),
            "concept must be the id of an existing concept",
        ),
        (
            json!({ "concept": concept, "by": "2" }),
            "by must be a finite number",
        ),
        (
            json!({ "concept": concept, "at": 1.5 }),
            "at must be a date",
        ),
    ] {
        let error = nesso.run("tally.test", params).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidParameter);
        assert!(error.message.contains(problem), "{error}");
    }
    let error = nesso.run("tally.other", json!({})).unwrap_err();
    assert_eq!(error.code, ErrorCode::UnknownCommand);
    assert!(
        error.message.ends_with("history.redo, tally.test"),
        "{error}"
    );
}

#[test]
fn a_plugin_gets_only_the_fields_it_asks_for() {
    let mut nesso = Nesso::with(
        r#"const { id } = nesso.run("project.create", { name: "Biology", pinned: true });
        const wanted = ["name", "note"];
        return [nesso.get(id, wanted), nesso.get(id, []), ...nesso.list("project", null, wanted)]
          .map(({ fields }) => fields);"#,
    );
    let name = json!({ "name": "Biology" });
    let expected = json!([name, {}, name]);
    assert_eq!(nesso.run("tally.test", json!({})), Ok(expected));
}

#[test]
fn a_plugin_sees_the_types_it_can_read() {
    let mut nesso = Nesso::with("return nesso.types()");
    let types = nesso.run("tally.test", json!({})).unwrap();
    let names: Vec<_> = types.as_object().unwrap().keys().collect();
    assert_eq!(names, ["concept", "project", "tally.count"]);
    let mut expected = manifest()["types"]["count"].clone();
    expected["personal"] = false.into();
    assert_eq!(types["tally.count"], expected);
}

#[test]
fn everything_a_command_does_is_one_step() {
    let mut nesso = Nesso::with(
        r#"const { id } = nesso.run("project.create", { name: "Biology" });
        if (!nesso.get(id)) throw new Error("it must see its own changes");
        const project = crypto.randomUUID();
        const concept = "a0000000-0000-4000-8000-000000000000";
        nesso.apply([
          { create: "project", id: project, fields: { name: "", note: "Draft" } },
          { create: "tally.count", fields: { concept: ref(concept), times: 1 } },
        ]);
        nesso.apply([
          { update: project, fields: { name: "Cells", note: null } },
          { update: `tally.count:${concept}`, fields: { last: 5 } },
        ]);
        nesso.apply([{ delete: id }]);
        return nesso.get(id);"#,
    );
    let before = nesso.records();
    assert_eq!(nesso.run("tally.test", json!({})), Ok(Json::Null));
    let projects = nesso.storage.document().list("project", &Fields::new());
    let [project] = &projects.unwrap()[..] else {
        panic!("one was deleted");
    };
    let name = ("name".into(), Value::Text("Cells".into()));
    assert_eq!(project.fields, Fields::from([name]));
    let count = nesso.storage.document().list("tally.count", &Fields::new());
    assert_eq!(count.unwrap()[0].fields["last"], Value::Date(5));
    nesso.run("history.undo", json!({})).unwrap();
    assert_eq!(nesso.records(), before);
}

#[test]
fn a_command_that_fails_changes_nothing() {
    let change = r#"nesso.run("project.create", { name: "Lost" });"#;
    let caught = "even if it catches the error";
    for (code, expected, message) in [
        (
            r#"throw new Error("Nothing to count")"#,
            "plugin-failed",
            "Nothing to count",
        ),
        ("null.x", "plugin-failed", "init.js:"),
        (
            "return (async () => 1)()",
            "plugin-failed",
            "can't be async",
        ),
        // Uncaught, so it says where.
        (
            r#"nesso.run("concept.delete", { id: "x" })"#,
            "invalid-parameter",
            "init.js:",
        ),
        (
            r#"try { nesso.run("concept.delete", { id: "x" }) } catch {}"#,
            "invalid-parameter",
            caught,
        ),
        (
            r#"try { nesso.apply([{ delete: "x" }]) } catch {}"#,
            "not-found",
            caught,
        ),
        (
            r#"nesso.apply({ delete: "x" })"#,
            "invalid-parameter",
            "a list",
        ),
        (
            r#"nesso.apply([{ delete: "x", id: "x" }])"#,
            "invalid-parameter",
            "An operation is",
        ),
        (
            r#"const id = crypto.randomUUID();
            nesso.apply([{ create: "project", id, fields: { name: "" } }, { update: id, fields: {} }])"#,
            "not-found",
            "if this apply creates it",
        ),
        (
            r#"nesso.apply([{ create: "project" }])"#,
            "invalid-value",
            "as an object",
        ),
        (
            r#"nesso.apply([{ create: "project", fields: { name: null } }])"#,
            "invalid-value",
            "leave it out",
        ),
        (
            r#"count({ concept: "a0000000-0000-4000-8000-000000000000", by: NaN })"#,
            "invalid-value",
            "times can't be",
        ),
        (
            r#"try { nesso.apply([{ delete: 1n }]) } catch {}"#,
            "invalid-parameter",
            caught,
        ),
        (
            r#"nesso.apply({ toJSON() { throw { toString: null } } })"#,
            "invalid-parameter",
            "written as JSON",
        ),
        (
            r#"Promise.resolve().then(() => { try { nesso.list("project") } catch {} })"#,
            "invalid-parameter",
            "after it returns",
        ),
        (
            r#"Promise.resolve().then(() => nesso.apply([])); return 1"#,
            "invalid-parameter",
            "after it returns",
        ),
        (
            r#"nesso.run("history.undo")"#,
            "unknown-command",
            "on its own",
        ),
        (
            r#"nesso.run("tally.test")"#,
            "unknown-command",
            "There is no command",
        ),
    ] {
        let error = Nesso::with(&format!("{change} {code}")).refused();
        assert_eq!(error.code.as_str(), expected, "{code}: {error}");
        assert!(error.message.starts_with("tally.test: "), "{error}");
        assert!(error.message.contains(message), "{code}: {error}");
    }
}

#[test]
fn several_commands_are_one_step_and_all_pass_or_none() {
    let mut nesso = Nesso::new();
    let params = json!({
        "concept": { "ref": "concept" },
        "by": { "type": "number", "optional": true },
        "wrong": { "type": "text", "optional": true }
    });
    let commands = json!({ "test": { "label": "Test", "params": params } });
    nesso.enable(
        commands,
        r#"if (p.wrong === "throws") throw new Error("Stopped");
        if (p.wrong === "never ends") while (true) {}
        if (p.wrong === "forbidden") nesso.run("concept.delete", { id: p.concept });
        return count(p).fields.times;"#,
    );
    let concept = &*id('a');
    let count = |by: i32| json!({ "concept": concept, "by": by });
    let run = |nesso: &mut Nesso, all: &[Json]| {
        let all = all.iter().map(|it| ("tally.test".into(), it.clone()));
        let (all, storage) = (all.collect(), &mut nesso.storage);
        nesso.plugins.run_all("tally", all, &person(), storage)
    };
    let before = nesso.records();
    for (wrong, code) in [
        (json!({}), "invalid-parameter"),
        (
            json!({ "concept": concept, "wrong": "throws" }),
            "plugin-failed",
        ),
        (
            json!({ "concept": concept, "wrong": "never ends" }),
            "plugin-failed",
        ),
        (
            json!({ "concept": concept, "wrong": "forbidden" }),
            "permission-denied",
        ),
    ] {
        let error = run(&mut nesso, &[count(1), wrong, count(2)]).unwrap_err();
        assert_eq!(error.code.as_str(), code, "{error}");
        assert_eq!(nesso.records(), before);
        let step = nesso.storage.document().next_undo().unwrap();
        assert_eq!(&*step.command, "concept.create");
    }

    // Each sees what the one before it did.
    let counted = run(&mut nesso, &[count(1), count(2), count(4)]);
    assert_eq!(counted, Ok(json!(7)));
    let after = nesso.records();
    let step = json!({ "command": "tally.test", "author": { "plugin": "tally" } });
    assert_eq!(nesso.run("history.undo", json!({})), Ok(step));
    assert_eq!(nesso.records(), before);
    nesso.run("history.redo", json!({})).unwrap();
    assert_eq!(nesso.records(), after);
}

#[test]
fn a_plugin_has_only_its_permissions() {
    for code in [
        r#"nesso.apply([{ update: "a0000000-0000-4000-8000-000000000000", fields: { name: "" } }])"#,
        r#"nesso.run("concept.create", { name: "" })"#,
    ] {
        let error = Nesso::with(code).refused();
        assert_eq!(
            error.code,
            ErrorCode::Core(Core::PermissionDenied),
            "{error}"
        );
    }
    // The code is there for whoever wants to go on.
    let read = r#"try { nesso.get(1n) } catch {} try { nesso.list("relation") } catch (error) { return error.code }"#;
    let answer = Nesso::with(read).run("tally.test", json!({}));
    assert_eq!(answer, Ok("permission-denied".into()));

    // All the records aren't all that a person can do.
    let mut all = manifest();
    (all["read"], all["write"]) = ("all".into(), "all".into());
    all["commands"] = json!({ "undo": { "label": "Undo" }, "write": { "label": "Write" } });
    let code = r#"const nesso = require("nesso");
        const undo = () => nesso.run("history.undo");
        const id = crypto.randomUUID();
        const write = () => nesso.apply([{ create: "relation-type", id, fields: { name: "" } }]);
        module.exports = { commands: { undo, write } };"#;
    let mut nesso = Nesso::new();
    nesso.add(&all, code).unwrap();
    nesso.run("tally.write", json!({})).unwrap();
    let error = nesso.run("tally.undo", json!({})).unwrap_err();
    assert_eq!(error.code, ErrorCode::UnknownCommand);

    // Otherwise an agent could do what only the plugin may.
    let mut nesso = Nesso::with("return 1");
    let agent = agent("helper", &["concept"], &["project"]);
    let result = nesso
        .plugins
        .run("tally.test", json!({}), &agent, &mut nesso.storage);
    let code = ErrorCode::Core(Core::PermissionDenied);
    assert_eq!(result.unwrap_err().code, code);
}

#[test]
fn a_plugin_that_never_ends_is_stopped() {
    for (code, message) in [
        ("while (true) {}", "too long"),
        ("task.defer(() => { while (true) {} })", "too long"),
        (
            "const all = []; while (true) all.push(new Array(1000).fill(0))",
            "too much memory",
        ),
    ] {
        let mut nesso = Nesso::with(&format!(
            r#"state.runs += 1;
            if (nesso.list("project").length) return state.runs;
            nesso.run("project.create", {{ name: "Lost" }});
            try {{ {code} }} catch {{}}"#
        ));
        let error = nesso.refused();
        assert_eq!(error.code, ErrorCode::PluginFailed);
        assert!(error.message.contains(message), "{error}");
        // It starts again, without the variables it had.
        nesso.run("project.create", json!({ "name": "" })).unwrap();
        assert_eq!(nesso.run("tally.test", json!({})), Ok(1.into()));
        assert_eq!(nesso.run("tally.test", json!({})), Ok(2.into()));
    }
}

#[test]
fn a_plugin_stopped_after_its_answer_starts_again() {
    let mut nesso = Nesso::with(
        r#"if (nesso.list("project").length) return 1;
        task.defer(() => { while (true) {} });
        throw new Error("Nothing to count");"#,
    );
    let error = nesso.refused();
    assert!(error.message.contains("Nothing to count"), "{error}");
    nesso.run("project.create", json!({ "name": "" })).unwrap();
    assert_eq!(nesso.run("tally.test", json!({})), Ok(1.into()));
}

#[test]
fn a_wrong_manifest_says_what_to_fix() {
    let changed = |path: &str, value: Json| {
        let mut manifest = manifest();
        let (parent, name) = path.rsplit_once('/').unwrap();
        manifest.pointer_mut(parent).unwrap()[name] = value;
        manifest
    };
    let count = "/types/count";
    let section = |field: &str, value: Json| {
        let mut section = json!({ "for": "concept", "label": "Studies", "view": "map" });
        section[field] = value;
        let mut manifest = changed("/sections", json!({ "studies": section }));
        manifest["views"] = json!({ "map": { "label": "Map" } });
        manifest
    };
    let command = |name: &str, value: Json| {
        let mut command = json!({ "label": "Do" });
        command[name] = value;
        changed("/commands", json!({ "do": command }))
    };
    for (manifest, problem) in [
        (json!([]), "nesso must be an object"),
        (changed("/api", json!("2.0")), "nesso.api must be \"0.1\""),
        (
            changed("/panels", json!({})),
            "remove nesso.panels; nesso can have api, commands, description, icon, id",
        ),
        (
            changed("/id", json!("Tally")),
            "nesso.id must be a name in lowercase letters",
        ),
        (
            changed("/id", json!("project")),
            "nesso.id can't be \"project\", which is Nesso's",
        ),
        (
            changed("/id", json!("membership")),
            "nesso.id can't be \"membership\", which is Nesso's",
        ),
        (
            changed("/id", json!("run")),
            "nesso.id can't be \"run\", which is Nesso's",
        ),
        (
            changed(
                "/commands",
                json!({ "do": { "label": "Do", "params": { "as": "text" } } }),
            ),
            "nesso.commands.do.params can't have \"as\"",
        ),
        (
            changed("/read", json!("concept")),
            "nesso.read must be a list of names",
        ),
        (
            changed("/write", json!("any")),
            "nesso.write must be a list of names, or \"all\"",
        ),
        (
            changed("/write", json!(["count"])),
            "nesso.write: there is no record type \"count\"",
        ),
        (
            changed(&format!("{count}/version"), json!("1")),
            "nesso.types.count.version must be",
        ),
        (
            changed(&format!("{count}/keys"), json!([])),
            "remove nesso.types.count.keys",
        ),
        (
            changed(&format!("{count}/fields/times"), json!("int")),
            "fields.times must be \"text\"",
        ),
        (
            changed(&format!("{count}/fields/times"), json!({ "ref": "x" })),
            "no record type \"x\"",
        ),
        (
            changed("/commands", json!({ "Do": {} })),
            "nesso.commands.Do must be a name",
        ),
        (
            changed("/commands", json!({ "do": {} })),
            "nesso.commands.do.label must be",
        ),
        (changed("/label", Json::Null), "nesso.label must be"),
        (
            changed("/description", json!({ "it": "Conta" })),
            "nesso.description must be",
        ),
        (
            changed("/icon", json!("rocket")),
            "nesso.icon must be one of arrow-right, book-open,",
        ),
        (
            changed(&format!("{count}/personal"), json!(1)),
            "nesso.types.count.personal must be true or false",
        ),
        (
            command("returns", json!("text")),
            "nesso.commands.do.returns can be \"file\" or \"picture\"",
        ),
        (
            command("params", json!({ "of": { "type": "file" } })),
            "nesso.commands.do.params.of.extensions must be a list like",
        ),
        (
            command(
                "params",
                json!({ "of": { "type": "file", "extensions": [".js"] } }),
            ),
            "nesso.commands.do.params.of.extensions must be a list like",
        ),
        (
            command(
                "params",
                json!({ "by": { "type": "number", "label": "By" } }),
            ),
            "nesso.commands.do.params.by: for now only a boolean can have a label",
        ),
        (
            changed("/views", json!({ "map": { "label": 1 } })),
            "nesso.views.map.label must be",
        ),
        (
            changed("/views", json!({ "map": { "label": { "it": "Mappa" } } })),
            "nesso.views.map.label must be",
        ),
        (
            changed(
                "/views",
                json!({ "map": { "label": { "en": "Map", "it": 1 } } }),
            ),
            "nesso.views.map.label must be",
        ),
        (
            section("label", Json::Null),
            "nesso.sections.studies.label must be",
        ),
        (
            section("for", json!("card")),
            "nesso.sections.studies.for: there is no record type \"card\"",
        ),
        (
            section("view", json!("graph")),
            "nesso.sections.studies.view must be the name of a view in nesso.views, not \"graph\"",
        ),
        (
            section("several", json!("yes")),
            "nesso.sections.studies.several must be true or false",
        ),
        (
            section("open", json!(true)),
            "remove nesso.sections.studies.open",
        ),
        // The core checks these.
        (
            changed(&format!("{count}/key"), json!(["times"])),
            "key field times must be",
        ),
        (
            changed("/types/Total", json!({ "version": 1 })),
            "\"tally.Total\" must be named",
        ),
    ] {
        let mut nesso = Nesso::new();
        let error = nesso.add(&manifest, "").unwrap_err();
        assert!(error.message.contains(problem), "{error}");
        assert_eq!(nesso.plugins.commands().len(), commands().len());
    }
}

#[test]
fn a_wrong_theme_says_what_to_fix() {
    let paper = include_str!("../../../../plugins/paper/package.json");
    let paper: Json = serde_json::from_str(paper).unwrap();
    let read = |parent: &str, name: &str, value: Json| {
        let mut nesso = paper["nesso"].clone();
        nesso.pointer_mut(parent).unwrap()[name] = value;
        let files = Sources::new().with("package.json", package(&nesso));
        Theme::of(&files, "en").map(|theme| theme.label)
    };
    assert_eq!(read("", "api", json!("0.1")).unwrap(), "Paper");
    let (theme, light, dark) = ("/theme", "/theme/light", "/theme/dark");
    let is_code = "nesso.theme.light.text must be a color, like \"#2f3237\"";
    for (parent, name, value, problem) in [
        ("", "views", json!({}), "remove nesso.views, or move it"),
        ("", "icon", json!("rocket"), "remove nesso.icon, or move it"),
        (theme, "font", json!("Geist"), "remove nesso.theme.font"),
        ("", "label", Json::Null, "nesso.label must be"),
        (
            theme,
            "dark",
            Json::Null,
            "nesso.theme.dark must be an object",
        ),
        (
            light,
            "hover",
            json!("#000000"),
            "remove nesso.theme.light.hover",
        ),
        (
            dark,
            "line",
            Json::Null,
            "nesso.theme.dark.line must be a color",
        ),
        (
            theme,
            "light",
            paper["nesso"]["theme"]["dark"].clone(),
            "nesso.theme.light.text must be darker than background",
        ),
        (
            theme,
            "dark",
            paper["nesso"]["theme"]["light"].clone(),
            "nesso.theme.dark.text must be lighter than background",
        ),
        (light, "text", json!("#000"), is_code),
        (light, "text", json!("#00000g"), is_code),
        (
            light,
            "muted",
            json!("#777777"),
            "nesso.theme.light.muted is hard to read on background: the contrast is 4.4",
        ),
        (
            light,
            "muted",
            json!("#777777"),
            "at least 4.5:1; make it darker, or background lighter",
        ),
        (
            dark,
            "surface",
            json!("#777777"),
            "nesso.theme.dark.text is hard to read on surface",
        ),
    ] {
        let error = read(parent, name, value).unwrap_err();
        assert!(error.message.contains(problem), "{error}");
    }

    let code = r#"throw new Error("it ran")"#;
    let error = Nesso::new().add(&paper["nesso"], code).unwrap_err();
    assert!(error.message.contains("a theme is only data"), "{error}");
}

#[test]
fn a_date_is_as_far_as_its_largest_unit_says() {
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    NOW.set(1_000 * DAY);
    for (away, text) in [
        (0, "1 minute ago"),
        (1, "in 1 minute"),
        (10 * MINUTE, "in 10 minutes"),
        (HOUR - 1, "in 1 hour"),
        (-2 * HOUR, "2 hours ago"),
        (DAY - 1, "in 1 day"),
        (13 * DAY, "in 13 days"),
        (-14 * DAY, "2 weeks ago"),
        (59 * DAY, "in 8 weeks"),
        (60 * DAY, "in 2 months"),
        (699 * DAY, "in 23 months"),
        (731 * DAY, "in 2 years"),
    ] {
        let body = format!("return nesso.fromNow(nesso.now() + {away});");
        let answer = Nesso::with(&body).run("tally.test", json!({})).unwrap();
        assert_eq!(answer, text);
    }
    for wrong in ["", "'tomorrow'", "NaN"] {
        let error = Nesso::with(&format!("nesso.fromNow({wrong});")).refused();
        assert!(error.message.contains("needs a date"), "{error}");
    }
}

#[test]
fn a_day_is_written_in_words() {
    for (at, text) in [
        ("'2026-12-25'", "Friday, 25 December 2026"),
        ("'2028-02-29', { short: true }", "Tue, 29 Feb"),
        // Another day in UTC, where the clock is ahead of it.
        (
            "new Date(2026, 11, 25, 0, 1).getTime()",
            "Friday, 25 December 2026",
        ),
    ] {
        let mut nesso = Nesso::with(&format!("return nesso.date({at});"));
        assert_eq!(nesso.run("tally.test", json!({})).unwrap(), text);
    }
    for wrong in [
        "",
        "'2026-02-29'",
        "'25/12/2026'",
        "'2026-12-25T10:00:00Z'",
        "NaN",
    ] {
        let error = Nesso::with(&format!("nesso.date({wrong});")).refused();
        assert!(error.message.contains("date needs"), "{error}");
    }
}

#[test]
fn a_plugin_speaks_the_language_of_the_window_or_english() {
    let code = r#"
        const nesso = require("nesso");
        const start = nesso.text({ en: "Start", it: "Inizia" });
        const wrong = [undefined, 1, ["a"], { it: "Inizia" }, { en: "Start", it: 1 }];
        const refused = (text) => {
          try { nesso.text(text); } catch (error) { return error.message.includes("English"); }
        };
        const later = () => nesso.fromNow(nesso.now() + 3 * 24 * 60 * 60 * 1000);
        const test = () => [start, nesso.text("FSRS"), wrong.every(refused), later(), nesso.date("2026-12-25")];
        module.exports = { commands: { test } };
    "#;
    for (language, label, start, later, day) in [
        (
            "en",
            "Test",
            "Start",
            "in 3 days",
            "Friday, 25 December 2026",
        ),
        (
            "it",
            "Prova",
            "Inizia",
            "tra 3 giorni",
            "venerdì 25 dicembre 2026",
        ),
        (
            "de",
            "Test",
            "Start",
            "in 3 Tagen",
            "Freitag, 25. Dezember 2026",
        ),
    ] {
        let mut nesso = Nesso::new();
        nesso.plugins = plugins(language);
        let mut manifest = manifest();
        manifest["commands"] = json!({ "test": { "label": { "en": "Test", "it": "Prova" } } });
        manifest["description"] = json!({ "it": "Conta" });
        let error = nesso.add(&manifest, code).unwrap_err();
        assert!(error.message.contains("with English"), "{error}");
        manifest["description"]["en"] = json!("Counts");
        nesso.add(&manifest, code).unwrap();
        assert_eq!(nesso.plugins.commands().last().unwrap().label, label);
        let answer = nesso.run("tally.test", json!({})).unwrap();
        assert_eq!(answer, json!([start, "FSRS", true, later, day]));
    }
}

#[test]
fn code_that_does_not_match_the_manifest_is_refused() {
    let mut nesso = Nesso::new();
    let mut manifest = manifest();
    manifest["commands"] = json!({ "test": { "label": "Test" } });
    for (code, problem) in [
        ("module.exports = {", "init.js"),
        ("module.exports = {}", "commands.test must be both"),
        (
            "module.exports = { commands: { test() {}, other() {} } }",
            "commands.other must be both",
        ),
        (
            "module.exports = { commands: { test() {} }, views: { test() {} } }",
            "views.test must be both",
        ),
        (
            "module.exports = { commands: { test() {} }, sections: { test() {} } }",
            "sections.test must be both",
        ),
        (
            r#"require("nesso").list("concept")"#,
            "only while a command runs",
        ),
        (r#"require("fs")"#, "module not found"),
        ("while (true) {}", "ran longer than"),
        (
            "module.exports = { commands: { get test() { task.defer(() => { while (true) {} }); return () => {} } } }",
            "ran longer than",
        ),
    ] {
        let error = nesso.add(&manifest, code).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidPlugin);
        assert!(error.message.starts_with("Plugin tally: "), "{error}");
        assert!(error.message.contains(problem), "{error}");
    }
    let no_code = Sources::new().with("package.json", package(&manifest));
    for (files, problem) in [
        (no_code, "add init.tsx or init.js"),
        (Sources::single(""), "no package.json"),
    ] {
        let error = nesso.plugins.enable(files, &mut nesso.storage).unwrap_err();
        assert!(error.message.contains(problem), "{error}");
    }

    let code = "module.exports = { commands: { test() {} } }";
    nesso.add(&manifest, code).unwrap();
    let error = nesso.add(&manifest, code).unwrap_err();
    assert!(error.message.contains("already enabled"), "{error}");
}

#[test]
fn records_outlive_their_plugin() {
    let mut nesso = Nesso::with(r#"count({ concept: "a0000000-0000-4000-8000-000000000000" })"#);
    nesso.run("tally.test", json!({})).unwrap();
    let before = nesso.records();
    let folder = nesso.folder;
    nesso.storage.close().map_err(|(_, error)| error).unwrap();

    // Without the plugin, the document opens with its records.
    let mut nesso = Nesso::open(folder);
    assert_eq!(nesso.records(), before);

    // A new version of the type can't convert them yet, so only the plugin isn't enabled.
    let mut newer = manifest();
    newer["types"]["count"]["version"] = json!(2);
    let error = nesso.add(&newer, "").unwrap_err();
    assert_eq!(error.code, ErrorCode::Core(Core::RecordTypeInUse));
    assert_eq!(nesso.records(), before);
    assert_eq!(nesso.plugins.commands().len(), commands().len());
    nesso.add(&manifest(), "").unwrap();

    // They still follow the concept they belong to.
    nesso
        .run("concept.delete", json!({ "id": *id('a') }))
        .unwrap();
    assert!(nesso.records().is_empty());
}

#[test]
fn a_refused_plugin_changes_no_declaration() {
    let mut nesso = Nesso::new();
    let mut manifest = manifest();
    manifest["types"]["another"] = json!({ "version": 1 });
    manifest["commands"] = json!({ "test": { "label": "Test" } });
    let code = r#"const [another] = nesso.list("tally.another");
        if (another) return nesso.apply([{ delete: another.id }]);
        count({ concept: "a0000000-0000-4000-8000-000000000000" });
        nesso.apply([{ create: "tally.another", id: crypto.randomUUID(), fields: {} }]);"#;
    let code = format!("{COUNT} module.exports = {{ commands: {{ test() {{ {code} }} }} }};");
    nesso.add(&manifest, &code).unwrap();
    nesso.run("tally.test", json!({})).unwrap();
    nesso.run("tally.test", json!({})).unwrap();

    // Only `count` has records, but undo can bring back one of `another`.
    nesso.plugins = plugins("en");
    for name in ["another", "count"] {
        manifest["types"][name]["version"] = json!(2);
    }
    let error = nesso.add(&manifest, &code).unwrap_err();
    assert_eq!(error.code, ErrorCode::Core(Core::RecordTypeInUse));
    nesso.run("history.undo", json!({})).unwrap();
    let another = nesso
        .storage
        .document()
        .list("tally.another", &Fields::new());
    assert_eq!(another.unwrap()[0].version, 1);
}
