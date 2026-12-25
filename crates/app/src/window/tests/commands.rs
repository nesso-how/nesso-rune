use super::*;
use crate::commands::{Phase as Command, for_a_file};
use crate::filter::{Mark, Part};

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

    /// Saves what is on screen under the name that Nesso proposes, which it returns with the file.
    fn save_image(&mut self) -> (String, Vec<u8>) {
        self.choose_command("Export as image");
        let (_, options) = self.ui.file_dialog().expect("it asks where");
        let name = options.file_name.clone().unwrap();
        let file = self.ui.state.scene.as_ref().unwrap().join(&name);
        self.choose_file(Some(&file));
        assert!(self.shows(&format!("Saved {name}"), &["status"]));
        (name, fs::read(file).unwrap())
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
        let requests = crate::commands::requests(&window.ui.state, theme(false));
        requests.map(|it| it.command.id).collect()
    };
    // The others need a concept or a place.
    let mut window = Window::scene("explorer");
    assert_eq!(ids(&window), ["export.image", "export.json", "import.json"]);
    window.click_on("list-item", "Graph, 3 concepts");
    assert_eq!(ids(&window), ["export.image", "export.json", "import.json"]);
    window.choose_command("Export as JSON");
    window.click("Continue");
    let file = window.ui.state.scene.as_ref().unwrap().join("all.json");
    window.choose_file(Some(&file));
    let all = fs::read_to_string(&file).unwrap();
    assert_eq!(all.matches(r#""@type":"project""#).count(), 4);
}

#[test]
fn what_is_on_screen_goes_to_an_image() {
    let mut window = Window::scene("map-boxes");
    let (name, image) = window.save_image();
    assert_eq!(name, "Memory - Map.png");
    assert!(image.starts_with(b"\x89PNG"));
    window.shortcut('a');
    let selected = window.ui.state.details.selected.clone();
    assert!(!selected.is_empty());
    // What is selected isn't in it, and stays so.
    assert!(window.save_image().1 == image);
    assert_eq!(window.ui.state.details.selected, selected);
    window.update(|nesso| nesso.set_dark(true));
    let dark = window.save_image().1;
    assert!(dark != image);
    // The buttons on screen still answer to their keys.
    window.write("g");
    assert!(window.save_image().1 != dark);

    assert_eq!(
        Window::scene("graph-few").save_image().0,
        "Nesso - Graph.png"
    );
}

#[test]
fn what_can_not_be_an_image_says_why() {
    let refuse = |mut window: Window, says: &str| {
        window.choose_command("Export as image");
        assert!(window.ui.file_dialog().is_none());
        let why = window.ui.state.refused.take().unwrap();
        assert!(why.contains(says), "{why}");
    };
    refuse(Window::scene("review"), "This view");
    refuse(Window::scene("project-empty"), "nothing to save");
    refuse(Window::scene("graph-empty"), "nothing to save");
    let mut window = Window::scene("graph-few");
    window.update(|nesso| {
        let graph = &mut nesso.graph;
        let projects = graph.places.projects.iter().map(|it| Some(it.id.clone()));
        for id in projects.chain([None]) {
            graph.filter.toggle(Part::Project(id), Mark::Hidden);
        }
    });
    refuse(window, "filter hides every concept");
}

#[test]
fn the_label_of_a_view_fits_in_the_name_of_a_file() {
    assert_eq!(for_a_file(" Map: 1/2\t\"new\"? "), "Map 1 2 new");
}
