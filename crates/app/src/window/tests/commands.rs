use super::*;
use crate::commands::Phase as Command;

const PERSONAL: &str = "Include personal data, such as your reviews";

impl Window {
    fn choose_command(&mut self, name: &str) {
        let of = explorer::title(&self.ui.state);
        self.click(&format!("Actions for {of}"));
        self.click_in_menu(name);
    }

    /// Answers the system's dialog.
    fn choose_file(&mut self, file: Option<&Path>) {
        let file = file.map(Path::to_owned);
        self.ui.resolve_file_dialog(file).unwrap();
        self.wait(|nesso| matches!(nesso.commands.phase, Command::Idle));
        self.frame();
    }

    fn is_refused(&self) -> bool {
        self.ui.state.refused.is_some()
    }
}

#[test]
fn a_project_goes_to_a_file_and_comes_back_as_a_copy() {
    let folder = Folder::new("export");
    fs::create_dir_all(&folder.0).unwrap();
    let file = folder.0.join("Memory.json");
    let mut window = Window::scene("explorer");
    let concepts = window.names("concept").len();
    let rated = nesso_host::records(window.document(), "concept", None)[0]
        .id
        .to_string();
    window.update(move |nesso| {
        let rating = json!({ "concept": rated, "rating": 3 });
        nesso.run("review.rate", rating).unwrap();
    });
    for (personal, ratings) in [(false, 0), (true, 1)] {
        window.choose_command("Export as JSON");
        if personal {
            window.click(PERSONAL);
        }
        window.click("Continue");
        // The second time, in place of the first.
        window.choose_file(Some(&file));
        assert!(window.shows("Saved Memory.json", &["status"]));
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches(r#""@type":"review.answer""#).count(), ratings);
    }
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);

    let projects = window.names("project").len();
    window.choose_command("Import JSON");
    window.choose_file(Some(&file));
    assert_eq!(window.names("project").len(), projects + 1);
    assert_eq!(window.names("concept").len(), concepts * 2);
    window.click_on("button", "Undo");
    assert_eq!(window.names("concept").len(), concepts);
    assert!(window.ui.state.done.is_none());

    // One without records, after one that has some: there is nothing of its own to undo.
    window.choose_command("Import JSON");
    window.choose_file(Some(&file));
    assert!(window.ui.state.done.as_ref().unwrap().can_undo);
    fs::write(
        &file,
        r#"{ "nesso": { "version": 1, "types": {} }, "@graph": [] }"#,
    )
    .unwrap();
    window.choose_command("Import JSON");
    window.choose_file(Some(&file));
    assert!(!window.ui.state.done.as_ref().unwrap().can_undo);
}

/// The menu is there in an empty document, in a graph without concepts, and whatever is selected.
#[test]
fn the_menu_is_always_there() {
    let mut from = Window::scene("hidden-details");
    assert!(from.selected().is_some());
    let file = from.ui.state.scene.as_ref().unwrap().join("Memory.json");
    from.choose_command("Export as JSON");
    from.click("Continue");
    from.choose_file(Some(&file));

    let mut window = Window::scene("first-launch");
    assert!(!window.shows("Undo", BUTTONS));
    window.choose_command("Import JSON");
    window.choose_file(Some(&file));
    assert_eq!(window.names("project"), ["Memory"]);

    let mut window = Window::scene("first-launch");
    window.run("project.create", json!({ "name": "Sky" }));
    assert_eq!(window.ui.state.explorer.open, None);
    window.choose_command("Import JSON");
    window.choose_file(None);
}

#[test]
fn giving_up_changes_nothing_and_a_problem_says_why() {
    let mut window = Window::scene("explorer");
    let before = window.document().next_undo().unwrap().command.clone();
    window.choose_command("Export as JSON");
    window.click("Cancel");
    assert!(matches!(window.ui.state.commands.phase, Command::Idle));
    window.choose_command("Export as JSON");
    window.click("Continue");
    window.choose_file(None);
    window.choose_command("Import JSON");
    window.choose_file(None);
    assert!(!window.is_refused() && window.ui.state.done.is_none());

    let folder = window.ui.state.scene.clone().unwrap();
    window.choose_command("Export as JSON");
    window.click("Continue");
    window.choose_file(Some(&folder.join("missing/Memory.json")));
    assert!(window.is_refused());
    fs::write(folder.join("wrong.json"), "{}").unwrap();
    for wrong in ["missing.json", "wrong.json"] {
        window.ui.state.refused = None;
        window.choose_command("Import JSON");
        window.choose_file(Some(&folder.join(wrong)));
        assert!(window.is_refused());
    }
    assert!(window.ui.state.done.is_none());
    assert_eq!(window.document().next_undo().unwrap().command, before);
}

#[test]
fn the_menu_has_what_the_window_can_ask_for() {
    let ids = |window: &Window| -> Vec<String> {
        let requests = crate::commands::requests(&window.ui.state);
        requests.map(|it| it.command.id).collect()
    };
    // The others need a concept or a place.
    let mut window = Window::scene("explorer");
    assert_eq!(ids(&window), ["export.json", "import.json"]);
    window.click_on("list-item", "Graph, 3 concepts");
    assert_eq!(ids(&window), ["export.json", "import.json"]);
    window.choose_command("Export as JSON");
    window.click("Continue");
    let file = window.ui.state.scene.as_ref().unwrap().join("all.json");
    window.choose_file(Some(&file));
    let all = fs::read_to_string(&file).unwrap();
    assert_eq!(all.matches(r#""@type":"project""#).count(), 4);
}
