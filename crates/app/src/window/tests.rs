use super::*;
use crate::{app, scenes::SCENES};
use nesso_core::Fields;
use rune::{Env, Key, Mods, Runtime};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

struct Window {
    ui: Runtime<Nesso>,
    time: f64,
}

impl Window {
    fn new() -> Self {
        let ui = app().headless_runtime((900.0, 640.0), Env::new(false, 1.0));
        let mut window = Self { ui, time: 0.0 };
        window.frame();
        window
    }

    fn scene(name: &str) -> Self {
        let mut window = Self::new();
        let (_, scene) = SCENES.iter().find(|(scene, _)| *scene == name).unwrap();
        window.update(scene);
        window
    }

    /// As from another thread. Changing the state directly wouldn't draw it.
    fn update(&mut self, change: impl FnOnce(&mut Nesso) + Send + 'static) {
        let handle = self.ui.state.handle.clone();
        handle.update(|nesso, _| change(nesso));
        self.frame();
    }

    /// A tree draws its rows only after it knows its height, hence more than one.
    fn frame(&mut self) {
        for _ in 0..4 {
            self.time += 0.1;
            self.ui.frame(self.time);
        }
    }

    fn wait(&mut self, done: impl Fn(&Nesso) -> bool) {
        let start = Instant::now();
        while !done(&self.ui.state) {
            assert!(start.elapsed() < Duration::from_secs(20), "it never came");
            thread::sleep(Duration::from_millis(5));
            self.frame();
        }
    }

    fn press(&mut self, key: Key, mods: Mods) {
        self.ui.key(KeyEvent { key, mods });
        self.frame();
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.press(Key::Text(letter.into()), Mods::default());
        }
    }

    fn click(&mut self, text: &str) {
        let tree = self.ui.accessibility_json();
        let (x, y) = middle(&tree, text).unwrap_or_else(|| panic!("no {text:?} in {tree:#}"));
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.ui.pointer_up(x, y);
        self.frame();
    }

    fn names(&self, type_name: &str) -> Vec<String> {
        let Phase::Open(storage) = &self.ui.state.phase else {
            panic!("the document isn't open");
        };
        let records = storage.document().list(type_name, &Fields::new());
        let mut names: Vec<_> = records
            .unwrap()
            .iter()
            .map(|record| match &record.fields["name"] {
                nesso_core::Value::Text(name) => name.to_string(),
                _ => panic!("a name is text"),
            })
            .collect();
        names.sort();
        names
    }
}

/// The middle of the button or row with this name.
fn middle(node: &rune::rune_json::Value, name: &str) -> Option<(f32, f32)> {
    let role = node["role"].as_str().unwrap_or_default();
    if node["name"] == name && ["button", "treeitem", "menuitem", "check-box"].contains(&role) {
        let side = |i: usize| node["bounds"][i].as_f64().unwrap() as f32;
        return Some((side(0) + side(2) / 2.0, side(1) + side(3) / 2.0));
    }
    let children = node.as_array().or_else(|| node["children"].as_array());
    children?.iter().find_map(|child| middle(child, name))
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("nesso-app-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn open(&self) -> Result<Storage, Error> {
        Storage::open(Path::new(&self.0), || 0, |_| {})
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // Nothing depends on it, and a test that failed may still have it open.
        fs::remove_dir_all(&self.0).ok();
    }
}

fn command() -> Mods {
    Mods {
        cmd: true,
        ..Mods::default()
    }
}

#[test]
fn a_new_project_is_named_where_it_appears() {
    let mut window = Window::scene("first-launch");
    window.click("New project");
    window.write("Biology");
    window.press(Key::Enter, Mods::default());
    assert_eq!(window.names("project"), ["Biology"]);

    window.press(Key::Command('z'), command());
    assert_eq!(window.names("project"), [""]);
    window.press(Key::Command('z'), command());
    assert!(window.names("project").is_empty());
}

#[test]
fn a_name_being_written_is_kept_when_something_else_is_pressed() {
    let mut window = Window::scene("first-launch");
    window.click("New project");
    window.write("Biology");
    window.click("New group");
    assert_eq!(window.names("project"), ["Biology"]);
}

#[test]
fn deleting_a_project_can_keep_its_concepts() {
    for (keep, left) in [(false, 0), (true, 3)] {
        let mut window = Window::scene("delete-project");
        if keep {
            window.click("Keep the 3 concepts that are only in this project");
        }
        window.click("Delete");
        assert!(!window.names("project").contains(&"Memory".into()));
        assert_eq!(window.names("concept").len(), left);
    }
}

#[test]
fn a_refused_change_is_shown() {
    let mut window = Window::scene("explorer");
    window.update(|nesso| {
        nesso.run("project.update", json!({ "id": "x" }));
    });
    window.click("Dismiss");
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn closing_waits_for_the_disk() {
    let folder = Folder::new("closing");
    let mut window = Window::new();
    window.ui.state.open(Ok(folder.0.clone()));
    window.wait(|nesso| matches!(nesso.phase, Phase::Open(_)));
    window.frame();
    window.click("New project");
    window.write("Biology");
    let answer = window.ui.request_quit(QuitReason::User);
    assert!(answer == QuitResponse::Defer);
    // Until it is closed nobody else can open it.
    let start = Instant::now();
    let storage = loop {
        match folder.open() {
            Ok(storage) => break storage,
            Err(error) => assert!(start.elapsed() < Duration::from_secs(20), "{error}"),
        }
    };
    let projects = storage.document().list("project", &Fields::new());
    let name = &projects.unwrap()[0].fields["name"];
    assert_eq!(*name, nesso_core::Value::Text("Biology".into()));
    let late = window.ui.state.run("project.create", json!({ "name": "" }));
    assert!(late.is_none());
    assert!(window.ui.state.refused.is_some());
}

#[test]
fn a_logout_goes_on_once_everything_is_saved() {
    let mut window = Window::scene("explorer");
    let answer = window.ui.request_quit(QuitReason::SessionEnd);
    assert!(answer == QuitResponse::Quit);
}

#[test]
fn a_document_that_cannot_be_saved_comes_back() {
    let folder = Folder::new("unsaved");
    let storage = Box::new(folder.open().unwrap());
    let error = folder.open().err().unwrap();
    let mut phase = Phase::Closing;
    let effects = step(&mut phase, Event::Closed(Err((storage, error))));
    assert!(matches!(phase, Phase::Open(_)));
    assert!(matches!(effects, Effects::One(Effect::WarnUnsaved(_))));
}

#[test]
fn closing_while_opening_quits_at_once() {
    let folder = Folder::new("opening");
    let mut phase = Phase::Opening;
    let effects = step(&mut phase, Event::Close);
    assert!(matches!(effects, Effects::One(Effect::Quit)));
    let opened = Event::Opened(folder.open().map(Box::new));
    assert!(matches!(step(&mut phase, opened), Effects::None));
    assert!(matches!(phase, Phase::Closing));
}
