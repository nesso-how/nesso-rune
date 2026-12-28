//! `nesso plugin new`, `test`, and `dev`, as typed in a terminal.

#![allow(clippy::unwrap_used)]

use serde_json::{Value as Json, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// A folder for a test, deleted when it ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let id = std::process::id();
        let folder = std::env::temp_dir().join(format!("nesso-plugin-{name}-{id}"));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    /// Whether it went well, and what it printed.
    fn nesso(&self, args: &[&str]) -> (bool, String) {
        let mut nesso = Command::new(env!("CARGO_BIN_EXE_nesso"));
        let nesso = nesso.args(args).current_dir(&self.0);
        let output = nesso.env("NESSO_DATA", self.0.join("data")).output();
        let output = output.unwrap();
        let ok = output.status.success();
        let text = if ok { output.stdout } else { output.stderr };
        (ok, String::from_utf8(text).unwrap())
    }

    /// The errors of the scenes of this plugin, by name, after what the code printed.
    fn test(&self, plugin: &str) -> Json {
        let (ok, text) = self.nesso(&["plugin", "test", plugin]);
        let start = text.find("[\n").unwrap_or_else(|| panic!("{text}"));
        let scenes: Json = serde_json::from_str(&text[start..]).unwrap();
        let scenes = scenes.as_array().unwrap();
        assert_eq!(ok, scenes.iter().all(|scene| scene["ok"] == true), "{text}");
        let error = |scene: &Json| {
            (
                scene["scene"].as_str().unwrap().to_owned(),
                scene["error"].clone(),
            )
        };
        scenes.iter().map(error).collect()
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.0.join(path), text).unwrap();
    }

    fn change(&self, path: &str, from: &str, to: &str) {
        let text = fs::read_to_string(self.0.join(path)).unwrap();
        assert!(text.contains(from), "{path} has no {from}");
        self.write(path, &text.replace(from, to));
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn a_new_plugin_works_without_touching_the_document() {
    let folder = Folder::new("new");
    // Opening it would fail, or change it.
    fs::create_dir(folder.0.join("data")).unwrap();
    let files = ["nesso.db", "settings.json", "window.json"].map(|name| format!("data/{name}"));
    files.iter().for_each(|file| folder.write(file, "precious"));
    #[cfg(unix)]
    let window = {
        let window = std::os::unix::net::UnixListener::bind(folder.0.join("data/nesso.sock"));
        let window = window.unwrap();
        window.set_nonblocking(true).unwrap();
        window
    };
    let count = || fs::read_dir(folder.0.join("data")).unwrap().count();
    let before = count();

    let (ok, text) = folder.nesso(&["plugin", "new", "habits"]);
    assert!(ok, "{text}");
    let (ok, text) = folder.nesso(&["plugin", "test", "habits", "--images", "images"]);
    assert!(ok, "{text}");
    let images =
        ["light", "dark"].map(|theme| Path::new("images").join(format!("start.{theme}.png")));
    let expected = json!([{ "scene": "start", "ok": true, "images": images }]);
    assert_eq!(serde_json::from_str::<Json>(&text).unwrap(), expected);
    let images = images.map(|image| fs::read(folder.0.join(image)).unwrap());
    assert!(images.iter().all(|image| image.starts_with(b"\x89PNG")));
    assert_ne!(images[0], images[1]);

    assert_eq!(count(), before);
    for file in files {
        assert_eq!(fs::read(folder.0.join(file)).unwrap(), b"precious");
    }
    #[cfg(unix)]
    assert!(window.accept().is_err(), "it asked the open window");

    // What is there already is never written over.
    let (ok, text) = folder.nesso(&["plugin", "new", "habits"]);
    assert!(!ok && text.contains("isn't empty"), "{text}");
    for name in ["project", "maps", "mist", "My habits"] {
        let (ok, text) = folder.nesso(&["plugin", "new", name]);
        assert!(!ok && text.contains("choose another"), "{text}");
        assert!(!folder.0.join(name).exists());
    }
}

#[test]
fn a_scene_that_fails_says_why_and_the_others_go_on() {
    let folder = Folder::new("fails");
    folder.nesso(&["plugin", "new", "habits"]);
    let scene = |name: &str, end: &str| {
        let text = format!(
            "import nesso from \"nesso\";
             const make = (name, params) => nesso.run(name + \".create\", params).id;
             export function prepare() {{
               const project = make(\"project\", {{ name: \"Memory\" }});
               const sleep = make(\"concept\", {{ name: \"Sleep\", project }});
               {end}"
        );
        folder.write(&format!("habits/scenes/{name}.ts"), &text);
    };
    let cases = [
        ("a", "while (true) {} }", "took too long"),
        (
            "b",
            "return { project, steps: [{ click: \"Chek\" }] } }",
            "Undo",
        ),
        (
            "c",
            "return { project, steps: [{ click: \"Check\" }] } }",
            "is disabled",
        ),
        (
            "d",
            "return { project, steps: [{ clik: \"Check\" }] } }",
            "a step is",
        ),
        ("e", "return { project, step: [] } }", "prepare returns"),
        ("f", "return { project: sleep } }", "no project"),
        ("g", "return { project, view: \"zz\" } }", "no view"),
        (
            "h",
            "return { project, select: [project] } }",
            "neither a concept",
        ),
        (
            "i",
            "return { project, steps: [{ run: \"habits.check\", params: {} }] } }",
            "step 1",
        ),
        (
            "j",
            "return { project } } export const check = () => false",
            "false",
        ),
        (
            "k",
            "return { project } } export const chek = () => {}",
            "chek",
        ),
        (
            "l",
            "return { project } } export const check = 5",
            "check is",
        ),
        (
            "m",
            "return { project, steps: [{ key: \"x\" }] } }",
            "shortcut",
        ),
    ];
    for (name, end, _) in cases {
        scene(name, end);
    }
    let errors = folder.test("habits");
    assert_eq!(errors["start"], Json::Null);
    for (name, _, expected) in cases {
        let error = errors[name].as_str().unwrap_or_default();
        assert!(error.contains(expected), "{name}: {error}");
    }

    folder.write("habits/scenes/a.old.ts", "");
    folder.write("habits/scenes/a.tsx", "");
    let (ok, text) = folder.nesso(&["plugin", "test", "habits"]);
    assert!(!ok && text.contains("Two scenes are called a;"), "{text}");
    for name in ["a.old.ts", "a.tsx"] {
        fs::remove_file(folder.0.join("habits/scenes").join(name)).unwrap();
    }

    let (ok, text) = folder.nesso(&["plugin", "test", "habits", "--scene", "start"]);
    assert!(ok, "{text}");
    let (ok, text) = folder.nesso(&["plugin", "test", "habits", "--scene", "zz"]);
    assert!(!ok && text.contains("there are: a, b,"), "{text}");
}

#[test]
fn a_plugin_that_fails_says_why() {
    let folder = Folder::new("broken");
    folder.nesso(&["plugin", "new", "habits"]);
    let code = "habits/init.tsx";
    folder.change(code, "gap={12}", "gapp={12}");
    let error = folder.test("habits")["start"].to_string();
    assert!(
        error.contains("no gapp") && error.contains("init.tsx:"),
        "{error}"
    );

    folder.change(code, "gapp={12}", "gap={12}");
    folder.change(
        code,
        "nesso.now() };",
        "nesso.now() }; throw new Error(\"No\");",
    );
    let error = folder.test("habits")["start"].to_string();
    assert!(error.contains("step 2") && error.contains("No"), "{error}");

    folder.change(code, "views = {", "views = ");
    let (ok, text) = folder.nesso(&["plugin", "test", "habits"]);
    assert!(
        !ok && text.contains("invalid-plugin") && text.contains("init.tsx:"),
        "{text}"
    );
    let (ok, text) = folder.nesso(&["plugin", "test", "."]);
    assert!(!ok && text.contains("nesso plugin new"), "{text}");
}

#[test]
fn a_scene_clicks_the_shapes_of_a_map() {
    let folder = Folder::new("maps");
    fs::create_dir_all(folder.0.join("maps/scenes")).unwrap();
    let maps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/maps");
    for file in fs::read_dir(maps).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), folder.0.join("maps").join(file.file_name())).unwrap();
    }
    // Two of the relations share a line.
    let scene = r#"
        import nesso from "nesso";
        let sleep;
        // The map puts them in the order of their ids.
        const id = (n) => `00000000-0000-4000-8000-00000000000${n}`;
        export function prepare() {
          const project = nesso.run("project.create", { name: "Memory" }).id;
          const [a, b, c, d] = ["Sleep", "Attention", "Mood", "Focus"].map(
            (name, n) => nesso.run("concept.create", { id: id(n), name, project }).id,
          );
          const connect = (source, target, type) =>
            nesso.run("relation.create", { source, target, type }).id;
          const shared = [connect(a, b, "helps"), connect(a, c, "helps")];
          const alone = connect(c, d, "causes");
          sleep = a;
          return { project, steps: [
            { click: shared }, { click: alone }, { click: "Invert" },
            { click: sleep }, { click: "Bold" },
          ] };
        }
        export function check() {
          const bold = nesso.list("maps.node", { bold: true });
          const { concept } = nesso.get(bold[0].fields.membership["@id"]).fields;
          const [turned] = nesso.list("relation").filter(({ fields }) =>
            nesso.get(fields.source["@id"]).fields.name === "Focus");
          return bold.length === 1 && concept["@id"] === sleep && turned !== undefined;
        }"#;
    folder.write("maps/scenes/click.ts", scene);
    // The open menu takes the second click on the concept.
    let menu = r#"
        import nesso from "nesso";
        export function prepare() {
          const project = nesso.run("project.create", { name: "Memory" }).id;
          const sleep = nesso.run("concept.create", { name: "Sleep", project }).id;
          return { project, steps: [
            { click: sleep }, { click: "Actions for Memory" }, { click: sleep },
          ] };
        }"#;
    folder.write("maps/scenes/menu.ts", menu);
    let errors = folder.test("maps");
    assert_eq!(errors["click"], Json::Null);
    let error = errors["menu"].as_str().unwrap();
    assert!(
        error.starts_with("step 3") && error.contains("covers it"),
        "{error}"
    );
}

#[test]
fn a_scene_presses_keys_and_sees_a_click_that_goes_nowhere() {
    let folder = Folder::new("keys");
    folder.nesso(&["plugin", "new", "habits"]);
    let code = r#"
        import nesso, { Scene, Button, Column } from "nesso";
        let gone = false;
        const shape = { type: "rects", points: [0, 0, 100, 100], ids: ["a"], color: "sky" };
        export const views = {
          today: () => gone
            ? <Column><Button shortcut="G" onPress={() => { gone = false; }}>a</Button></Column>
            : <Scene layers={[shape]} onClick={() => { gone = true; }} />,
        };"#;
    folder.write("habits/init.tsx", code);
    let package = r#"{ "nesso": {
        "id": "habits", "api": "0.1", "label": "Habits", "views": { "today": { "label": "Today" } }
    } }"#;
    folder.write("habits/package.json", package);
    for (name, steps) in [
        (
            "start",
            r#"{ click: "a" }, { click: "a" }, { click: "a" }, { key: "g" }"#,
        ),
        ("twice", r#"{ click: "a" }, { key: "g" }, { key: "g" }"#),
    ] {
        let scene = format!(
            "import nesso from \"nesso\";
             export const prepare = () => ({{
               project: nesso.run(\"project.create\", {{ name: \"Memory\" }}).id,
               steps: [{steps}],
             }});"
        );
        folder.write(&format!("habits/scenes/{name}.ts"), &scene);
    }
    let errors = folder.test("habits");
    assert_eq!(errors["start"], Json::Null);
    let error = errors["twice"].as_str().unwrap();
    assert!(error.starts_with("step 3"), "{error}");
}

/// With Nesso closed: the tests of the window load it there.
#[test]
fn a_plugin_that_the_person_agreed_to_is_known_with_the_window_closed() {
    let folder = Folder::new("dev");
    folder.nesso(&["plugin", "new", "habits"]);
    let real = fs::canonicalize(folder.0.join("habits")).unwrap();
    fs::create_dir(folder.0.join("data")).unwrap();
    let settings = |read: Json| {
        let habits = json!({ "folder": real, "read": read, "write": [] });
        let settings = json!({ "agents": { "claude": "edit" }, "plugins": { "habits": habits } });
        folder.write("data/settings.json", &settings.to_string());
    };
    settings(json!(["concept", "membership", "project"]));
    let list = "nesso.list('habits.check').length";
    let list = ["run", "-e", list, "--as", "claude"];
    assert_eq!(folder.nesso(&list), (true, "0\n".into()));
    assert!(folder.nesso(&["help", "habits"]).0);

    for args in [&["habits"][..], &["--stop", "habits"]] {
        let args = [&["plugin", "dev"], args, &["--as", "claude"]].concat();
        let (ok, text) = folder.nesso(&args);
        assert!(!ok && text.contains("window-closed"), "{text}");
    }

    // The code now wants more than that.
    settings(json!(["concept"]));
    assert!(!folder.nesso(&["help", "habits"]).0);
    let id = "00000000-0000-4000-8000-000000000000";
    let check = ["habits", "check", "--concept", id, "--as", "claude"];
    let (ok, text) = folder.nesso(&check);
    assert!(!ok && text.contains("plugin-wants-more"), "{text}");
    #[cfg(windows)]
    assert!(text.contains("with nesso plugin dev .\""), "{text}");

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&real, real.join("again")).unwrap();
        let (ok, text) = folder.nesso(&["plugin", "test", "habits"]);
        assert!(!ok && text.contains("remove the link"), "{text}");
    }
}
