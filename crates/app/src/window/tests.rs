use super::*;
use crate::{app, scenes::SCENES};
use nesso_core::{Author, Fields, Record};
use rune::{Env, Key, Mods, Runtime};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

mod agents;
mod backups;
mod boxes;
mod clipboard;
mod colors;
mod commands;
mod components;
mod connections;
mod folders;
mod graph;
mod import;
mod limits;
mod map;
mod measure;
mod note;
mod panels;
mod recovery;
mod remembered;
mod rename;
mod review;
mod search;
mod sections;
mod selection;
mod settings;
mod sync;
mod updates;

/// A project of the sample.
const METHODS: &str = "Methods of research in the cognitive sciences";

struct Window {
    ui: Runtime<Nesso>,
}

impl Window {
    fn new() -> Self {
        let ui = app(Settings::default()).headless_runtime((900.0, 640.0), Env::new(false, 1.0));
        let mut window = Self { ui };
        window.frame();
        window
    }

    /// With the document in this folder.
    fn in_folder(folder: &Folder) -> Self {
        let mut window = Self::new();
        window.ui.state.open(Ok(folder.0.clone()), &Json::Null);
        window.wait_open();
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

    fn run(&mut self, command: &'static str, params: Json) {
        self.update(move |nesso| drop(nesso.run(command, params).unwrap()));
    }

    /// A tree draws its rows only after it knows its height, hence more than one.
    fn frame(&mut self) {
        for _ in 0..4 {
            self.ui.frame(0.1);
        }
    }

    /// As an input method does with an accent or a word not finished yet.
    fn compose(&mut self, text: &str) {
        self.ui
            .ime(rune::Ime::Preedit(text.into(), None, Vec::new()));
        self.frame();
    }

    fn wait(&mut self, done: impl Fn(&Nesso) -> bool) {
        let start = Instant::now();
        while !done(&self.ui.state) {
            assert!(start.elapsed() < Duration::from_secs(20), "it never came");
            thread::sleep(Duration::from_millis(5));
            self.frame();
        }
    }

    fn wait_open(&mut self) {
        self.wait(|nesso| matches!(nesso.phase, Phase::Open(_)));
        self.frame();
    }

    /// At once, as on a logout.
    fn quit(&mut self) {
        assert!(self.ui.request_quit(QuitReason::SessionEnd) == QuitResponse::Quit);
    }

    fn press(&mut self, key: Key) {
        self.press_with(Mods::default(), key);
    }

    fn shortcut(&mut self, letter: char) {
        self.press_with(command(), Key::Command(letter));
    }

    fn press_with(&mut self, mods: Mods, key: Key) {
        self.ui.key(KeyEvent { key, mods });
        self.frame();
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.press(Key::Text(letter.into()));
        }
    }

    /// Where something with this name and one of these roles is.
    fn find(&self, name: &str, roles: &[&str]) -> (f32, f32) {
        let tree = self.ui.accessibility_json();
        find(&tree, name, roles).unwrap_or_else(|| panic!("no {name:?} in {tree:#}"))
    }

    fn shows(&self, name: &str, roles: &[&str]) -> bool {
        find(&self.ui.accessibility_json(), name, roles).is_some()
    }

    fn click(&mut self, name: &str) {
        self.click_at(self.find(name, BUTTONS));
    }

    fn click_at(&mut self, (x, y): (f32, f32)) {
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.release((x, y));
    }

    fn release(&mut self, (x, y): (f32, f32)) {
        self.ui.pointer_up(x, y);
        self.frame();
    }

    /// The Explorer has buttons and rows with the same names.
    fn click_in_menu(&mut self, item: &str) {
        self.click_at(self.find(item, &["menu-item", "menu-item-radio"]));
    }

    /// For names that something of another role has too.
    fn click_on(&mut self, role: &str, name: &str) {
        self.click_at(self.find(name, &[role]));
    }

    /// Picks up a row and holds it over another, `part` of the way down.
    fn drag(&mut self, row: &str, over: &str, part: f32) -> (f32, f32) {
        let (x, y) = self.find(row, BUTTONS);
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.ui.pointer_move(x, y + 12.0);
        self.frame();
        // Found only now: a title can appear when the drag starts.
        let (x, y) = self.find(over, BUTTONS);
        let y = y + (part - 0.5) * 36.0;
        self.ui.pointer_move(x, y);
        self.frame();
        (x, y)
    }

    fn drop(&mut self, row: &str, over: &str, part: f32) {
        let at = self.drag(row, over, part);
        self.release(at);
    }

    fn document(&self) -> &Document {
        self.ui.state.document().expect("the document is open")
    }

    /// The groups in order, each with its projects, and then the projects without one.
    fn order(&self) -> String {
        let document = self.document();
        let name = |record: &Record| {
            let name = record.text("name").unwrap().chars();
            name.take(7).collect::<String>()
        };
        let projects = nesso_host::ordered(document, "project");
        let inside = |group: Option<&nesso_core::Id>| {
            let inside = projects.iter().filter(|p| p.reference("group") == group);
            inside.map(|p| name(p)).collect::<Vec<_>>().join(", ")
        };
        let groups = nesso_host::ordered(document, "group");
        let groups = groups.iter();
        let groups = groups.map(|group| format!("{}: {}; ", name(group), inside(Some(&group.id))));
        groups.collect::<String>() + &inside(None)
    }

    fn names(&self, type_name: &str) -> Vec<String> {
        let records = nesso_host::ordered(self.document(), type_name);
        let names = records.iter().map(|record| record.text("name").unwrap());
        names.map(str::to_owned).collect()
    }
}

/// The roles of buttons and rows.
const BUTTONS: &[&str] = &["button", "tree-item", "check-box"];

/// The middle of the first with this name and one of these roles.
fn find(node: &rune::rune_json::Value, name: &str, roles: &[&str]) -> Option<(f32, f32)> {
    let [x, y, width, height] = bounds(node, name, roles)?;
    Some((x + width / 2.0, y + height / 2.0))
}

/// Its left, its top, its width, and its height.
fn bounds(node: &rune::rune_json::Value, name: &str, roles: &[&str]) -> Option<[f32; 4]> {
    let role = node["role"].as_str().unwrap_or_default();
    if node["name"] == name && roles.contains(&role) {
        return Some([0, 1, 2, 3].map(|i| node["bounds"][i].as_f64().unwrap() as f32));
    }
    let children = node.as_array().or_else(|| node["children"].as_array());
    children?
        .iter()
        .find_map(|child| bounds(child, name, roles))
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("nesso-app-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn made(name: &str) -> Self {
        let folder = Self::new(name);
        fs::create_dir_all(&folder.0).unwrap();
        folder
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
    window.press(Key::Enter);
    assert_eq!(window.names("project"), ["Biology"]);

    window.shortcut('z');
    assert_eq!(window.names("project"), [""]);
    window.shortcut('z');
    assert!(window.names("project").is_empty());
}

#[test]
fn undo_and_redo_have_buttons_that_first_save_what_is_written() {
    let mut window = Window::scene("concept");
    window.click_on("text-input", "Name");
    window.write("s");
    window.click("Undo");
    assert_eq!(window.selected(), Some("Forgetting curve"));
    window.click("Redo");
    assert_eq!(window.selected(), Some("Forgetting curves"));
    // There is nothing more to redo, and the button does nothing.
    window.click("Redo");
    assert_eq!(window.selected(), Some("Forgetting curves"));
    assert_eq!(window.ui.state.refused, None);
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
fn a_name_scrolled_out_of_view_is_kept_too() {
    type Next = fn(&mut Window);
    let nexts: [(&str, Next); 3] = [
        ("a command", |w| w.click("New group")),
        ("a drag", |w| {
            w.drag("Reading list", "History", 0.5);
        }),
        ("a note", |w| {
            w.click_on("multiline-text-input", "Note");
            w.write("Life");
            w.press(Key::Tab);
        }),
    ];
    let is_there = |window: &Window| window.names("project").contains(&"Biology".into());
    for (what, next) in nexts {
        let mut window = Window::scene("explorer");
        window.update(|nesso| {
            for i in 0..40 {
                nesso.run("project.create", json!({ "name": format!("Project {i}") }));
            }
        });
        window.click("New project");
        window.write("Biology");
        window.ui.wheel_xy(100.0, 400.0, 0.0, 5000.0);
        window.frame();
        next(&mut window);
        assert!(is_there(&window), "{what}");
        if what != "a drag" {
            undo(&mut window);
            assert!(is_there(&window), "{what}");
        }
        undo(&mut window);
        assert!(!is_there(&window), "{what}");
    }
}

#[test]
fn a_menu_opens_from_the_keyboard_at_its_button() {
    let mut window = Window::scene("concept");
    let (x, y) = window.find("More", BUTTONS);
    let handle = window.ui.state.handle.clone();
    handle.update(|_, tx| tx.focus(details::MENU, true));
    window.frame();
    window.press(Key::Text(" ".into()));
    let at = window.ui.state.details.menu.expect("the menu is open");
    assert!((at.x - x).abs() < 20.0 && (at.y - y).abs() < 20.0, "{at:?}");
}

#[test]
fn deleting_a_group_keeps_its_projects() {
    let mut window = Window::scene("delete-group");
    window.click("Delete");
    assert_eq!(window.names("group"), ["History"]);
    assert_eq!(window.names("project").len(), 4);
}

#[test]
fn deleting_a_project_can_keep_its_concepts() {
    for (keep, left) in [(false, 1), (true, 3)] {
        let mut window = Window::scene("delete-project");
        if keep {
            window.click("Keep the 2 concepts that are only in this project");
        }
        window.click("Delete");
        assert!(!window.names("project").contains(&"Memory".into()));
        assert_eq!(window.names("concept").len(), left);
    }
}

#[test]
fn rows_go_where_they_are_dropped() {
    let mut window = Window::scene("explorer");
    let open = window.ui.state.explorer.open.clone();
    let start = "Psychol: Memory, Methods; History: ; Reading, ";
    assert_eq!(window.order(), start);
    for (row, over, part, order) in [
        (
            "Reading list",
            METHODS,
            0.2,
            "Psychol: Memory, Reading, Methods; History: ; ",
        ),
        (
            METHODS,
            "No projects",
            0.5,
            "Psychol: Memory, Reading; History: Methods; ",
        ),
        (
            "Untitled",
            METHODS,
            // In the space under it.
            1.02,
            "Psychol: Memory, Reading; History: Methods, ; ",
        ),
        // The title for the projects without a group appears with the drag.
        (
            "Reading list",
            "Projects",
            0.5,
            "Psychol: Memory; History: Methods, ; Reading",
        ),
        (
            "History",
            "Psychology",
            0.2,
            "History: Methods, ; Psychol: Memory; Reading",
        ),
        (
            "History",
            "Reading list",
            0.5,
            "Psychol: Memory; History: Methods, ; Reading",
        ),
    ] {
        window.drop(row, over, part);
        assert_eq!(window.order(), order, "{row} over {over}");
        assert_eq!(window.ui.state.refused, None);
        assert_eq!(window.ui.state.explorer.open, open);
    }
}

#[test]
fn a_drop_counts_even_without_a_frame_before_it() {
    let mut window = Window::scene("explorer");
    let (x, y) = window.find("Reading list", BUTTONS);
    let to = window.find("No projects", BUTTONS);
    window.ui.pointer_move(x, y);
    window.ui.pointer_down(x, y);
    window.ui.pointer_move(to.0, to.1);
    window.release(to);
    assert_eq!(
        window.order(),
        "Psychol: Memory, Methods; History: Reading; "
    );
}

#[test]
fn the_menu_moves_a_project() {
    for (choice, order) in [
        (
            "Move down",
            "Psychol: Methods, Memory; History: ; Reading, ",
        ),
        (
            "Psychology",
            "Psychol: Memory, Methods; History: ; Reading, ",
        ),
        ("History", "Psychol: Methods; History: Memory; Reading, "),
        (
            "New group",
            "Psychol: Methods; History: ; : Memory; Reading, ",
        ),
    ] {
        let mut window = Window::scene("menu");
        let before = window.order();
        window.click_in_menu(choice);
        assert_eq!(window.order(), order, "{choice}");
        if order != before {
            undo(&mut window);
            assert_eq!(window.order(), before, "{choice}");
        }
    }
}

#[test]
fn escape_and_pinned_rows_move_nothing() {
    let mut window = Window::scene("explorer");
    let before = window.order();
    let end = window.drag("Reading list", "History", 0.5);
    window.press(Key::Escape);
    window.release(end);
    assert_eq!(window.order(), before);

    // The first "Memory" is the pinned one.
    window.drop("Memory", "History", 0.5);
    window.drop("Reading list", "Pinned", 0.5);
    assert_eq!(window.order(), before);
}

#[test]
fn a_refused_change_is_shown() {
    let mut window = Window::scene("explorer");
    window.update(|nesso| {
        nesso.run("project.update", json!({ "id": "x" }));
    });
    window.click("Close");
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn closing_waits_for_the_disk() {
    // On a logout the window waits for it, on the others it answers at once and closes later.
    let cases = [
        ("name", QuitReason::User, QuitResponse::Defer),
        ("note", QuitReason::User, QuitResponse::Defer),
        ("note", QuitReason::SessionEnd, QuitResponse::Quit),
    ];
    for (field, reason, expected) in cases {
        let folder = Folder::new(&format!("closing-{field}-{}", reason.is_session_end()));
        let mut window = Window::in_folder(&folder);
        window.click("New project");
        if field == "note" {
            window.click_on("multiline-text-input", "Note");
        }
        window.write("Biolog");
        window.compose("y");
        assert!(window.ui.request_quit(reason) == expected);
        // Until it is closed nobody else can open it.
        let start = Instant::now();
        let storage = loop {
            match folder.open() {
                Ok(storage) => break storage,
                Err(error) => assert!(start.elapsed() < Duration::from_secs(20), "{error}"),
            }
        };
        let projects = storage.document().list("project", &Fields::new());
        assert_eq!(projects.unwrap()[0].text(field), Some("Biology"));
        let late = window.ui.state.run("project.create", json!({ "name": "" }));
        assert!(late.is_none());
        assert!(window.ui.state.refused.is_some());
    }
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
    let opened = Event::Opened(load(&folder.0, Start::Document, |_| {}));
    assert!(matches!(step(&mut phase, opened), Effects::None));
    assert!(matches!(phase, Phase::Closed));
}

/// Those of the projects and concepts whose note isn't empty.
fn notes(window: &Window) -> Vec<String> {
    let records = ["project", "concept"].map(|t| nesso_host::ordered(window.document(), t));
    let notes = records.iter().flatten().filter_map(|r| r.text("note"));
    notes
        .filter(|note| !note.is_empty())
        .map(str::to_owned)
        .collect()
}

fn undo(window: &mut Window) {
    window.run("history.undo", json!({}));
}

#[test]
fn a_new_concept_is_described_in_the_panel() {
    let mut window = Window::scene("project-empty");
    window.click("New concept");
    window.write("Cell");
    window.click_on("multiline-text-input", "Note");
    window.write("The unit");
    window.press(Key::Enter);
    window.write("of life");
    window.press(Key::Tab);
    assert!(window.names("concept").contains(&"Cell".into()));
    assert!(notes(&window).contains(&"The unit\nof life".into()));

    undo(&mut window);
    assert!(!notes(&window).contains(&"The unit\nof life".into()));
    assert!(window.names("concept").contains(&"Cell".into()));
    undo(&mut window);
    undo(&mut window);
    // It was selected, and is no longer there.
    assert_eq!(window.names("concept").len(), 3);
    assert!(window.ui.state.details.selected.is_empty());
}

#[test]
fn a_note_is_saved_as_it_is_written_and_undone_whole() {
    let mut window = Window::scene("project-empty");
    let saved = |window: &Window, note: &str| notes(window).contains(&note.into());
    window.click_on("multiline-text-input", "Note");
    window.write("Li");
    assert!(saved(&window, "Li"));
    // Looking at another window isn't leaving the note.
    window.ui.window_focus(false);
    window.ui.window_focus(true);
    window.frame();
    window.write("fe");
    assert!(saved(&window, "Life"));
    window.press(Key::Tab);

    window.click_on("multiline-text-input", "Note");
    window.write("!");
    window.press(Key::Tab);
    undo(&mut window);
    assert!(saved(&window, "Life"));
    undo(&mut window);
    assert_eq!(notes(&window).len(), 2, "those of the sample");
    assert!(window.names("project").contains(&"Biology".into()));
}

#[test]
fn a_name_and_a_note_are_two_steps() {
    let mut window = Window::scene("project-empty");
    window.click_on("text-input", "Name");
    window.shortcut('a');
    window.write("Botany");
    window.press(Key::Tab);
    window.write("Life");
    assert!(notes(&window).contains(&"Life".into()));
    window.press(Key::Tab);
    undo(&mut window);
    assert_eq!(notes(&window).len(), 2, "those of the sample");
    assert!(window.names("project").contains(&"Botany".into()));
    undo(&mut window);
    assert!(window.names("project").contains(&"Biology".into()));
}

#[test]
fn undo_in_a_note_never_goes_past_it() {
    let mut window = Window::scene("project-empty");
    window.click_on("multiline-text-input", "Note");
    window.write("Life");
    for _ in 0..3 {
        window.shortcut('z');
    }
    assert_eq!(notes(&window).len(), 2, "those of the sample");
    assert!(window.names("project").contains(&"Biology".into()));
    // The note is as it was, so what is left to undo is the project.
    window.press(Key::Tab);
    undo(&mut window);
    assert!(!window.names("project").contains(&"Biology".into()));
}

#[test]
fn a_composition_is_kept_by_whatever_ends_it() {
    type End = fn(&mut Window);
    let ends: [(&str, End); 3] = [
        ("another window", |w| w.ui.window_focus(false)),
        ("another project", |w| w.click("Reading list")),
        ("a selection without a click", |w| {
            w.update(|nesso| details::go(nesso, None, None));
        }),
    ];
    for (what, end) in ends {
        let mut window = Window::scene("project-empty");
        window.click_on("multiline-text-input", "Note");
        window.write("Caf");
        window.compose("é");
        assert!(notes(&window).contains(&"Caf".into()), "{what}");
        end(&mut window);
        window.frame();
        assert!(notes(&window).contains(&"Café".into()), "{what}");
        undo(&mut window);
        assert_eq!(notes(&window).len(), 2, "{what}: those of the sample");
    }
}

#[test]
fn what_is_being_written_is_saved_whatever_comes_next() {
    type Next = fn(&mut Window);
    let cases: [(&str, Next); 7] = [
        ("Tab", |w| w.press(Key::Tab)),
        ("another window", |w| w.ui.window_focus(false)),
        ("another concept", |w| w.click_on("label", "Working memory")),
        ("another project", |w| w.click("Reading list")),
        ("the project", |w| w.click_on("link", "Memory")),
        ("a new concept", |w| w.click("New concept")),
        ("a command", |w| {
            w.run("project.create", json!({ "name": "Biology" }));
        }),
    ];
    for (what, next) in cases {
        let mut window = Window::scene("concept");
        window.click_on("text-input", "Name");
        window.shortcut('a');
        window.write("Mine");
        assert!(!window.names("concept").contains(&"Mine".into()));
        next(&mut window);
        window.frame();
        assert!(window.names("concept").contains(&"Mine".into()), "{what}");
    }
}

/// Leaving the name would save what is written so far.
#[cfg(target_os = "linux")]
#[test]
fn the_menu_of_a_field_leaves_it_the_focus_but_no_key() {
    let mut window = Window::scene("concept");
    let before = window.names("concept");
    let is_open = |window: &Window| window.shows("Select All", &["menu-item"]);
    let hold_enter = |window: &mut Window| {
        let (key, mods) = (Key::Enter, Mods::default());
        window.ui.repeat_key(KeyEvent { key, mods });
        window.frame();
    };
    for (role, field) in [("multiline-text-input", "Note"), ("text-input", "Name")] {
        window.click_on(role, field);
        window.write("Old");
        let (x, y) = window.find(field, &[role]);
        window.ui.secondary_down(x, y);
        window.ui.secondary_up(x, y);
        window.frame();
        let written = notes(&window);
        window.write("f");
        assert_eq!(notes(&window), written);
        if field == "Note" {
            for _ in 0..2 {
                window.press(Key::Down);
            }
            hold_enter(&mut window);
            assert!(is_open(&window), "held since before the menu");
            window.press(Key::Enter);
            hold_enter(&mut window);
        } else {
            window.click_in_menu("Select All");
        }
        assert!(!is_open(&window));
        window.write("New");
    }
    assert!(notes(&window).contains(&"New".into()));
    assert_eq!(window.names("concept"), before);
    window.press(Key::Enter);
    assert_eq!(window.names("concept")[0], "New");
}

#[test]
fn a_name_can_be_given_up_but_not_emptied() {
    for (text, end, name) in [
        ("New", Key::Enter, "New"),
        ("New", Key::Escape, "Forgetting curve"),
        ("", Key::Enter, "Forgetting curve"),
    ] {
        let mut window = Window::scene("concept");
        let selected = window.ui.state.details.selected.clone();
        window.click_on("text-input", "Name");
        window.shortcut('a');
        window.press(Key::Backspace);
        window.write(text);
        window.press(end);
        assert_eq!(window.names("concept")[0], name);
        // Esc only leaves the field: a second one goes back to the project.
        assert_eq!(window.ui.state.details.selected, selected);
        window.press(Key::Escape);
        assert!(window.ui.state.details.selected.is_empty());
    }
}

#[test]
fn leaving_a_text_as_it_was_is_not_a_change() {
    let mut window = Window::scene("concept");
    window.click_on("multiline-text-input", "Note");
    window.press(Key::Tab);
    window.shortcut('z');
    // The last change of the sample: the concept is added to another project.
    assert_eq!(window.ui.state.details.concepts.len(), 3);
    window.click(METHODS);
    assert!(window.ui.state.details.concepts.is_empty());
}

#[test]
fn delete_keeps_a_concept_that_is_in_another_project() {
    for (concept, left) in [("Forgetting curve", 3), ("Working memory", 2)] {
        let mut window = Window::scene("explorer");
        window.click_on("label", concept);
        window.press(Key::Delete);
        assert_eq!(window.names("concept").len(), left, "{concept}");
        assert_eq!(window.ui.state.details.concepts.len(), 2);
        assert!(window.ui.state.details.selected.is_empty());
    }
}

#[test]
fn delete_in_the_explorer_or_in_a_text_leaves_the_concept() {
    let mut window = Window::scene("concept");
    window.click_on("multiline-text-input", "Note");
    window.press(Key::Backspace);
    window.click("Pinned");
    window.press(Key::Delete);
    window.press(Key::Backspace);
    assert_eq!(window.ui.state.details.concepts.len(), 3);
    // The empty edge.
    window.click_on("label", "Working memory");
    window.click_at((4.0, 540.0));
    window.press(Key::Delete);
    assert_eq!(window.ui.state.details.concepts.len(), 3);
}

#[test]
fn the_menu_removes_or_deletes_a_concept() {
    for (item, left) in [("Remove from project", 3), ("Delete concept", 2)] {
        let mut window = Window::scene("concept");
        window.click_on("label", "Working memory");
        window.click("More");
        window.click_in_menu(item);
        assert_eq!(window.names("concept").len(), left, "{item}");
        assert_eq!(window.ui.state.details.concepts.len(), 2);
    }

    let mut window = Window::scene("concept");
    window.click("More");
    window.click_in_menu("Delete concept");
    assert_eq!(window.names("concept").len(), 3);
    window.click("Delete");
    assert_eq!(window.names("concept").len(), 2);
}

#[test]
fn a_project_opened_from_the_panel_keeps_the_concept() {
    let mut window = Window::scene("concept");
    let selected = window.ui.state.details.selected.clone();
    window.click_on("list-item", METHODS);
    assert_eq!(explorer::title(&window.ui.state), METHODS);
    assert_eq!(window.ui.state.details.selected, selected);
    // From the Explorer it doesn't.
    window.click("Memory");
    assert!(window.ui.state.details.selected.is_empty());
}

#[test]
fn a_text_that_cannot_be_saved_stays_in_its_field() {
    let mut window = Window::scene("concept");
    let selected = window.ui.state.details.selected.clone();
    window.click_on("multiline-text-input", "Note");
    let open = mem::replace(&mut window.ui.state.phase, Phase::Closing);
    window.write("Mine");
    window.update(|nesso| details::go(nesso, None, None));
    window.ui.state.phase = open;
    assert!(window.ui.state.refused.is_some());
    assert_eq!(window.ui.state.details.selected, selected);
    window.update(|nesso| details::go(nesso, None, None));
    assert!(notes(&window).iter().any(|note| note.contains("Mine")));
}

#[test]
fn a_name_with_spaces_around_it_is_not_a_change() {
    let mut window = Window::scene("project-empty");
    let project = window.ui.state.explorer.open.clone();
    window.update(|nesso| {
        let cell = json!({ "name": "Cell ", "project": project });
        let cell = nesso.run("concept.create", cell);
        let cell = cell.unwrap()["id"].as_str().map(str::to_owned);
        details::go(nesso, project, cell);
    });
    undo(&mut window);
    assert_eq!(window.names("concept").len(), 3);
}
