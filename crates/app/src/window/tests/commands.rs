use super::*;
use crate::clipboard::cut_here;
use crate::commands::{Phase as Command, for_a_file};
use crate::filter::{Mark, Part};
use nesso_ui::components::scene::Layer;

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
        self.choose_command("Export PNG");
        let (_, options) = self.ui.file_dialog().expect("it asks where");
        let name = options.file_name.clone().unwrap();
        let file = self.ui.state.scene.as_ref().unwrap().join(&name);
        self.choose_file(Some(&file));
        assert!(self.shows(&format!("Saved {name}"), &["status"]));
        self.click_on("button", "Open");
        assert_eq!(self.ui.take_path_requests().len(), 1);
        (name, fs::read(file).unwrap())
    }

    fn is_refused(&self) -> bool {
        self.ui.state.refused.is_some()
    }
}

#[test]
fn a_project_goes_to_a_file_and_comes_back_with_the_same_concepts() {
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
        window.choose_command("Export JSON");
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
    assert_eq!(window.names("concept").len(), concepts);
    let said = format!("Imported 1 project and {concepts} concepts");
    assert!(window.shows(&said, &["status"]));
    window.click_on("button", "Undo");
    assert_eq!(window.names("project").len(), projects);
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
    from.choose_command("Export JSON");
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
    window.choose_command("Export JSON");
    window.click("Cancel");
    assert!(matches!(window.ui.state.commands.phase, Command::Idle));
    window.choose_command("Export JSON");
    window.click("Continue");
    window.choose_file(None);
    window.choose_command("Import JSON");
    window.choose_file(None);
    assert!(!window.is_refused() && window.ui.state.done.is_none());

    let folder = window.ui.state.scene.clone().unwrap();
    window.choose_command("Export JSON");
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
fn a_command_of_a_plugin_turned_off_stops() {
    let turn_off = |window: &mut Window, plugin: &'static str| {
        let handle = window.ui.state.handle.clone();
        handle.update(move |nesso, _| {
            let off = json!({ plugin: false });
            crate::settings::choose(nesso, "plugins", off);
        });
        window.frame();
        window.wait(|nesso| nesso.settings.saving.is_empty());
        window.frame();
    };
    let mut window = Window::scene("explorer");
    let file = window.ui.state.scene.as_ref().unwrap().join("Memory.json");
    window.choose_command("Export JSON");
    window.click("Continue");
    window.choose_file(Some(&file));
    window.ui.state.done = None;

    window.choose_command("Export JSON");
    turn_off(&mut window, "export");
    assert!(matches!(window.ui.state.commands.phase, Command::Idle));
    let projects = window.names("project");
    window.choose_command("Import JSON");
    turn_off(&mut window, "import");
    window.choose_file(Some(&file));
    assert_eq!(window.names("project"), projects);
    assert!(!window.is_refused() && window.ui.state.done.is_none());
    // Nothing is left to choose.
    assert!(!window.shows("Actions for Memory", BUTTONS));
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
    window.choose_command("Export JSON");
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
    // What is selected or cut isn't in it, and stays so.
    assert!(window.save_image().1 == image);
    assert_eq!(window.ui.state.details.selected, selected);
    window.shortcut('x');
    assert!(!cut_here(&window.ui.state).is_empty());
    assert!(window.save_image().1 == image);
    window.update(|nesso| nesso.settings.choices.dark = Some(true));
    let dark = window.save_image().1;
    assert!(dark != image);
    // The buttons on screen still answer to their keys.
    window.write("g");
    assert!(window.save_image().1 != dark);

    let mut window = Window::graph();
    let (name, image) = window.save_image();
    assert_eq!(name, "Nesso - Graph.png");
    window.shortcut('a');
    window.update(|nesso| {
        let project = nesso.graph.places.projects[0].id.clone();
        nesso.graph.pointed = Some(Part::Project(Some(project)));
        nesso.graph.hovered = nesso.details.selected.first().cloned();
        assert!(nesso.graph.hovered.is_some());
    });
    assert!(window.save_image().1 == image);
}

#[test]
fn a_hint_is_only_on_screen() {
    const HINT: &str = "Select a concept and drag its dot to another";
    let window = Window::scene("explorer");
    assert!(window.shows(HINT, &["label"]));
    let nesso = &window.ui.state;
    let view = crate::center::shown(nesso).unwrap();
    let layers = plugins::layers(nesso, theme(false), view).unwrap().unwrap();
    let mut texts = layers.iter().filter_map(|layer| match layer {
        Layer::Texts { texts, .. } => Some(texts),
        _ => None,
    });
    assert!(texts.clone().count() > 0);
    assert!(!texts.any(|texts| texts.iter().any(|text| text == HINT)));
}

/// A plugin whose command deletes the open project and returns a picture of this view.
fn drawing(view: &str) -> Window {
    let project = json!({ "ref": "project" });
    let draw = json!({ "label": "Draw", "params": { "project": project }, "returns": "picture" });
    let package = json!({ "nesso": {
        "api": "0.1",
        "label": "Test",
        "id": "test",
        "write": ["project"],
        "commands": { "draw": draw },
        "views": { "view": { "label": "Day / night" } },
    } });
    let code = format!(
        r#"import nesso, {{ Scene, Text }} from "nesso";
        export const commands = {{ draw({{ project: id }}) {{
          nesso.run("project.delete", {{ id }});
          return {{ name: "Sky: 1/2?" }};
        }} }};
        export const views = {{ view: () => {view} }};"#
    );
    components::plugin(&package.to_string(), &code)
}

#[test]
fn the_picture_is_made_before_the_command_runs() {
    let point = "[0, 0, 9, 9]";
    let scene = |points: &str| {
        let layer = format!(r#"{{ type: "rects", points: {points}, color: "text" }}"#);
        format!("<Scene layers={{[{layer}]}} />")
    };
    let mut window = drawing(&scene(point));
    let projects = window.names("project").len();
    window.choose_command("Draw");
    let (_, options) = window.ui.file_dialog().expect("it asks where");
    let name = options.file_name.as_deref();
    assert_eq!(name, Some("Sky 1 2 - Day night.png"));
    assert_eq!(window.names("project").len(), projects - 1);

    for wrong in ["<Text>Hi</Text>", &scene("[0, 0, 3e6, 9]")] {
        let mut window = drawing(wrong);
        window.choose_command("Draw");
        assert!(window.ui.file_dialog().is_none());
        assert!(window.is_refused());
        assert_eq!(window.names("project").len(), projects, "{wrong}");
    }
}

#[test]
fn what_can_not_be_an_image_says_why() {
    let refuse = |mut window: Window, says: &str| {
        window.choose_command("Export PNG");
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
fn the_name_of_a_file_has_only_what_it_can() {
    for (name, expected) in [
        (" Map: 1/2\t\"new\"? .json", "Map 1 2 new.json"),
        ("Day/night", "Day night"),
        ("What?", "What"),
        ("???.json", "Nesso.json"),
    ] {
        assert_eq!(for_a_file(name), expected);
    }
}
