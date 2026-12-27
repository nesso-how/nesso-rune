use super::*;
use crate::{commands::tests::editor, person, storage::tests::Folder};
use nesso_core::{Author, ErrorCode as Core};
use rune_psychoscript::ScriptOptions;

/// With one command, `test`, that gives back its parameters.
pub(super) fn plugin(id: &str, code: &str) -> Sources {
    let fields = json!({ "times": { "type": "number", "optional": true } });
    let nesso = json!({
        "id": id,
        "api": "0.1",
        "label": "Test",
        "write": ["project"],
        "commands": { "test": { "label": "Test it", "params": fields } },
    });
    let package = json!({ "name": "nesso-plugin", "nesso": nesso }).to_string();
    Sources::single(code).with("package.json", package)
}

pub(super) const CODE: &str = r#"module.exports = { commands: { test: (params) => {
    require("nesso").run("project.create", { name: "From a plugin" });
    return params;
} } };"#;

pub(super) struct Terminal(pub(super) Folder);

impl Terminal {
    pub(super) fn new() -> Self {
        let folder = Folder::new();
        let settings = json!({ "agents": {
            "claude": "edit", "reader": "read", "tally": "edit"
        } });
        fs::write(folder.0.join("settings.json"), settings.to_string()).unwrap();
        Self(folder)
    }

    pub(super) fn answer(
        &self,
        args: &[&str],
        input: &str,
        plugin: Sources,
    ) -> Result<Answer, Error> {
        let args = args.iter().map(|&arg| arg.into()).collect();
        let plugins = Plugins::new(ScriptOptions::new(), |_, _, _, _| {}, "en", || 0);
        let folder = || Ok(self.0.0.clone());
        let input = input.as_bytes();
        answer(args, input, folder, plugins, [plugin], [], no_scene)
    }

    fn run_with(&self, args: &[&str], input: &str, plugin: Sources) -> Result<String, Error> {
        let answer = self.answer(args, input, plugin)?;
        Ok(answer.expect("only a window answers with an error"))
    }

    fn run(&self, args: &[&str]) -> Result<Json, Error> {
        let answer = self.run_with(args, "", plugin("tally", CODE))?;
        Ok(serde_json::from_str(&answer).unwrap())
    }
}

/// `crates/app` tests the scenes, because only it can draw them.
fn no_scene(_: &Trial, _: &str) -> Result<Tried, Error> {
    unreachable!("no test here runs one")
}

#[test]
fn who_finds_the_document_in_use_waits_for_it() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    let terminal = Terminal::new();
    let storage = terminal.0.open().unwrap();
    let delay = Duration::from_millis(200);
    let start = Instant::now();
    let answer = thread::scope(|scope| {
        let command =
            scope.spawn(|| terminal.run(&["run", "-e", "nesso.list('concept')", "--as", "reader"]));
        thread::sleep(delay);
        drop(storage);
        command.join().unwrap()
    });
    assert_eq!(answer, Ok(json!([])));
    assert!(start.elapsed() >= delay);
}

#[cfg(windows)]
#[test]
fn without_a_connection_a_command_leaves_the_open_document_alone() {
    let terminal = Terminal::new();
    let storage = terminal.0.open().unwrap();
    listen(&terminal.0.0, Vec::new, |_, _| unreachable!()).unwrap();
    storage.settle();
    let before = terminal.0.files();
    let args = ["concept", "create", "--name", "Lost", "--as", "claude"];
    let error = terminal.run(&args).unwrap_err();
    assert_eq!(error.code, ErrorCode::InUse);
    assert!(
        storage
            .document()
            .list("concept", &Default::default())
            .unwrap()
            .is_empty()
    );
    assert_eq!(terminal.0.files(), before);
}

#[test]
fn with_the_window_closed_an_agent_only_reads() {
    let terminal = Terminal::new();
    let mut storage = terminal.0.open().unwrap();
    let params = json!({ "name": "Sleep" });
    storage.run("concept.create", params, &person()).unwrap();
    storage.close().map_err(|(_, error)| error).unwrap();

    let read = [
        "run",
        "-e",
        "nesso.list('concept').map((it) => it.fields.name)",
    ];
    let denied = ErrorCode::Core(Core::PermissionDenied);
    for (agent, code) in [
        ("--as=claude", ErrorCode::WindowClosed),
        ("--as=reader", denied),
    ] {
        for args in [
            &["concept", "create", "--name", "Lost"][..],
            &["run", "-e", "nesso.run('concept.create', { name: 'Lost' })"],
            &["tally", "test"],
            &["history", "undo"],
            &["history", "redo"],
        ] {
            let error = terminal.run(&[args, &[agent]].concat()).unwrap_err();
            assert_eq!(error.code, code, "{args:?}");
        }
        let names = terminal.run(&[&read[..], &[agent]].concat());
        assert_eq!(names, Ok(json!(["Sleep"])));
    }
}

#[test]
fn asking_what_a_closed_window_shows_leaves_no_trace() {
    let terminal = Terminal::new();
    let files = || fs::read_dir(&terminal.0.0).unwrap().count();
    let before = files();
    let error = terminal.run(&["window", "--as", "reader"]).unwrap_err();
    assert_eq!((error.code, files()), (ErrorCode::WindowClosed, before));
}

#[test]
fn a_reader_finds_the_projects_and_what_is_in_them() {
    let terminal = Terminal::new();
    let mut storage = terminal.0.open().unwrap();
    let mut create = |command: &str, params: Json| {
        let made = storage.run(command, params, &person()).unwrap();
        made["id"].clone()
    };
    let learning = create("project.create", json!({ "name": "Learning" }));
    let art = create("project.create", json!({ "name": "art" }));
    let mut concept = |name, project| {
        create(
            "concept.create",
            json!({ "name": name, "project": project }),
        )
    };
    let sleep = concept("Sleep", &learning);
    let memory = concept("Memory", &learning);
    let elsewhere = concept("Elsewhere", &art);
    let mut relate = |params| create("relation.create", params);
    let helps = relate(json!({ "source": sleep, "target": memory, "type": "helps" }));
    let unnamed = relate(json!({ "source": memory, "target": sleep }));
    relate(json!({ "source": sleep, "target": elsewhere }));
    storage.close().map_err(|(_, error)| error).unwrap();

    let show = |id: &str| terminal.run(&["project", "show", "--id", id, "--as", "reader"]);
    let projects = json!([{ "id": art, "name": "art" }, { "id": learning, "name": "Learning" }]);
    let list = ["project", "list", "--as", "reader"];
    assert_eq!(terminal.run(&list), Ok(projects));
    let mut shown = show(learning.as_str().unwrap()).unwrap();
    let relations = shown["relations"].as_array_mut().unwrap();
    relations.sort_by_key(|relation| relation["text"].to_string());
    let expected = json!({
        "name": "Learning",
        "concepts": [{ "id": memory, "name": "Memory" }, { "id": sleep, "name": "Sleep" }],
        "relations": [
            { "id": unnamed, "text": "Memory → Sleep" },
            { "id": helps, "text": "Sleep helps Memory" },
        ],
    });
    assert_eq!(shown, expected);
    assert!(show(sleep.as_str().unwrap()).is_err(), "it isn't a project");
}

#[test]
fn who_has_no_permission_or_a_plugin_s_name_is_refused() {
    let terminal = Terminal::new();
    let error = terminal.run(&["run", "-e", "1"]).unwrap_err();
    assert_eq!(error.code, ErrorCode::Core(Core::PermissionDenied));
    let error = terminal.run(&["--as", "tally", "run", "-e", "1"]);
    assert_eq!(error.unwrap_err().code, ErrorCode::InvalidParameter);
}

#[test]
fn a_script_comes_from_a_file_the_line_or_the_input() {
    let terminal = Terminal::new();
    let file = terminal.0.0.join("script.ts");
    fs::write(&file, "const three: number = 3; three").unwrap();
    let file = file.to_str().unwrap();
    for (args, answer) in [
        (&["run"][..], "1"),
        (&["run", "-e", "2"], "2"),
        (&["run", file], "3"),
    ] {
        let args = [args, &["--as", "reader"]].concat();
        let given = terminal.run_with(&args, "1", plugin("tally", CODE));
        assert_eq!(given.unwrap(), answer);
    }
    for args in [&["run", "-e"][..], &["run", "none.js"], &["run", file, "x"]] {
        let args = [args, &["--as", "reader"]].concat();
        let error = terminal.run(&args).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidParameter);
    }
}

#[test]
fn an_agent_runs_the_commands_of_plugins_as_itself() {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
    let mut plugins = Plugins::new(ScriptOptions::new(), |_, _, _, _| {}, "en", || 0);
    plugins.enable(plugin("tally", CODE), &mut storage).unwrap();
    for (caller, author) in [
        (person(), Author::Plugin("tally".into())),
        (editor("claude"), Author::Agent("claude".into())),
    ] {
        let asked = Asked::Command(vec!["tally".into(), "test".into()]);
        let request = Request {
            agent: "claude".into(),
            asked,
        };
        request.run(&caller, &plugins, &mut storage).unwrap();
        let step = storage.document().next_undo().unwrap();
        assert_eq!((&step.author, &*step.command), (&author, "tally.test"));
    }
    storage.close().map_err(|(_, error)| error).unwrap();
}

#[test]
fn parameters_are_read_by_their_kind() {
    let field = |kind| nesso_core::Field {
        kind,
        required: false,
    };
    let command = Command {
        params: [
            ("name".into(), field(FieldKind::Text)),
            ("order".into(), field(FieldKind::Number)),
            ("pinned".into(), field(FieldKind::Bool)),
        ]
        .into(),
        ..find("project.create", commands()).unwrap()
    };
    let read = |line: &str| {
        let flags: Vec<_> = line.split(' ').map(String::from).collect();
        params(&command, &flags)
    };
    for (line, expected) in [
        (
            "--name 12 --order -1.5",
            json!({ "name": "12", "order": -1.5 }),
        ),
        (
            "--pinned --name=a=b",
            json!({ "pinned": true, "name": "a=b" }),
        ),
        ("--pinned false", json!({ "pinned": false })),
        // The command refuses these, and says what it wants.
        (
            "--order many --pinned yes",
            json!({ "order": "many", "pinned": "yes" }),
        ),
        ("--other 1", json!({ "other": "1" })),
    ] {
        assert_eq!(read(line), Ok(expected), "{line}");
    }
    for (line, problem) in [
        ("--name a b", "\"b\" belongs to no parameter"),
        ("--name --pinned", "--name needs a value"),
        ("--name a --name b", "--name is there twice"),
    ] {
        let error = read(line).unwrap_err();
        assert!(error.message.contains(problem), "{error}");
    }
}

#[test]
fn a_plugin_that_does_not_work_stops_only_itself() {
    let terminal = Terminal::new();
    let run = |args: &[&str]| terminal.run_with(args, "", plugin("tally", "null.x"));
    run(&["run", "-e", "1", "--as", "claude"]).unwrap();
    for (args, code) in [
        (&["tally", "test"][..], ErrorCode::InvalidPlugin),
        (&["concpt", "create"], ErrorCode::UnknownCommand),
        (
            &["run", "-e", "nesso.run('concpt.create')"],
            ErrorCode::UnknownCommand,
        ),
    ] {
        let error = run(&[args, &["--as", "claude"]].concat()).unwrap_err();
        assert_eq!(error.code, code, "{error}");
    }
    // Its name is still taken.
    let error = run(&["run", "-e", "1", "--as", "tally"]).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidParameter);
}

#[test]
fn a_plugin_that_is_off_has_no_commands() {
    let terminal = Terminal::new();
    let run = |args: &[&str]| terminal.run_with(args, "", plugin("tally", "null.x"));
    let help = ["help", "tally", "test"];
    assert!(run(&["help"]).unwrap().contains("tally"));
    run(&help).unwrap();
    crate::settings::choose(&terminal.0.0, "plugins", json!({ "tally": false })).unwrap();
    assert!(!run(&["help"]).unwrap().contains("tally"));
    for help in [&help[..], &help[..2]] {
        assert_eq!(run(help).unwrap_err().code, ErrorCode::UnknownCommand);
    }
    let error = run(&["tally", "test", "--as", "claude"]).unwrap_err();
    assert_eq!(error.code, ErrorCode::PluginOff);
    assert!(error.message.contains("turn it on"), "{error}");
    // Its name is still taken.
    let error = run(&["run", "-e", "1", "--as", "tally"]).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidParameter);
    let list = ["project", "list", "--as", "claude"];
    let with = |name: &str, value: Json| {
        let mut settings = json!({ "agents": { "claude": "edit" }, "plugins": { "tally": false } });
        settings[name] = value;
        fs::write(terminal.0.0.join("settings.json"), settings.to_string()).unwrap();
    };
    // What is wrong elsewhere in the settings turns nothing on, and stops nothing.
    with("theme", json!(true));
    assert!(!run(&["help"]).unwrap().contains("tally"));
    run(&list).unwrap();
    // Without knowing which are off, help shows them all and nothing runs.
    with("plugins", json!(["tally"]));
    assert!(run(&["help"]).unwrap().contains("tally"));
    assert_eq!(run(&list).unwrap_err().code, ErrorCode::InvalidSettings);
}

#[test]
fn a_picture_is_left_to_the_window() {
    let commands = json!({ "it": { "label": "Draw it", "returns": "picture" } });
    let nesso = json!({ "id": "draw", "api": "0.1", "label": "Draw", "commands": commands });
    let package = json!({ "name": "nesso-plugin-draw", "nesso": nesso }).to_string();
    let code = "exports.commands = { it() { throw Error('it ran') } }";
    let draw = Sources::single(code).with("package.json", package);
    let terminal = Terminal::new();
    let ask = |args: &[&str]| terminal.run_with(args, "", draw.clone());
    let error = ask(&["draw", "it", "--as", "claude"]).unwrap_err();
    assert_eq!(error.message, format!("draw.it: {ONLY_WINDOW}"));
    let help = ask(&["help", "draw", "it"]).unwrap();
    assert_eq!(help, format!("nesso draw it\nDraw it\n{ONLY_WINDOW}"));
}

#[test]
fn help_needs_no_document() {
    let ask = |args: &[&str]| {
        let args = args.iter().map(|&arg| arg.into()).collect();
        let plugins = Plugins::new(ScriptOptions::new(), |_, _, _, _| {}, "en", || 0);
        let folder = || Err(Error::new(ErrorCode::Missing, "no folder"));
        let files = [plugin("tally", CODE)];
        let answer = answer(args, "".as_bytes(), folder, plugins, files, [], no_scene);
        answer.map(Result::unwrap)
    };
    let all = ask(&[]).unwrap();
    for line in [
        "concept   create, update",
        "tally     test\n",
        "nesso help run",
    ] {
        assert!(all.contains(line), "{line}");
    }
    assert_eq!(ask(&["help"]).as_ref(), Ok(&all));
    let scripts = ask(&["help", "run"]).unwrap();
    assert!(scripts.contains("concept: name (text)"), "{scripts}");
    assert_eq!(ask(&["run", "--help"]).as_ref(), Ok(&scripts));
    let one = "nesso tally test\nTest it\n  --times  a finite number (optional)";
    assert_eq!(ask(&["help", "tally", "test"]).as_deref(), Ok(one));
    assert_eq!(ask(&["tally", "test", "--help"]).as_deref(), Ok(one));
    assert_eq!(ask(&["help", "tally"]).as_deref(), Ok(one));
    let group = ask(&["help", "concept"]).unwrap();
    assert!(group.starts_with("nesso concept create\n"), "{group}");
    assert!(
        group.contains("(optional)\n\nnesso concept delete\n"),
        "{group}"
    );
    let plugin = ask(&["help", "plugin"]).unwrap();
    assert!(plugin.contains("nesso plugin new"), "{plugin}");
    assert_eq!(ask(&["plugin"]).as_ref(), Ok(&plugin));
    // Agents are told to say who they are in every command.
    let spec = ask(&["plugin", "spec", "--as", "claude"]).unwrap();
    assert!(spec.starts_with("# Writing a plugin"), "{spec}");
    let error = ask(&["help", "tally", "none"]).unwrap_err();
    assert_eq!(error.code, ErrorCode::UnknownCommand);
}
