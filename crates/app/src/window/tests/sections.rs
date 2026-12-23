//! What plugins show in the panel.

use super::*;
use nesso_core::Value;
use nesso_host::Sources;

/// The names of a view and of three sections, each of which stops when what it is about has its
/// name, or draws a scene if that is "Scene". The first two are about concepts, the third about
/// relations.
const PARTS: [&str; 4] = ["Center", "One", "Any", "Lines"];

fn with_sections(scene: &str) -> Window {
    let mut window = Window::scene(scene);
    let package = json!({ "nesso": {
        "api": "0.1",
        "id": "test",
        "read": ["concept", "relation"],
        "views": { "center": { "label": "Center" } },
        "sections": {
            "one": { "for": "concept", "label": "One", "view": "center" },
            "any": { "for": "concept", "label": "Any", "several": true },
            "lines": { "for": "relation", "label": "Lines", "several": true },
        },
    } });
    let code = r#"
        const [ui, nesso] = [require("@rune/ui"), require("nesso")];
        const part = (name) => (view, { project, selection }) => {
            if (selection.some((id) => nesso.get(id).fields.name === name)) throw new Error("no");
            const scene = selection.some((id) => nesso.get(id).fields.name === "Scene");
            if (scene) return ui.scene({ layers: [] });
            const label = `${name} ${selection.length} ${project ? "here" : "anywhere"}`;
            const onPress = () => nesso.select([]);
            return ui.button({ icon: "bold", label, pressed: false, onPress });
        };
        const sections = { one: part("One"), any: part("Any"), lines: part("Lines") };
        module.exports = { views: { center: part("Center") }, sections };"#;
    let files = Sources::new()
        .with("package.json", package.to_string())
        .with("init.js", code);
    window.update(move |nesso| map::enable(nesso, files));
    window
}

impl Window {
    /// Which of the parts are drawn, with what they say after their name.
    fn parts(&self, says: &str) -> Vec<&str> {
        let there = |name: &&str| self.shows(&format!("{name} {says}"), BUTTONS);
        PARTS.into_iter().filter(there).collect()
    }

    fn stopped(&self) -> Vec<&str> {
        let there = |name: &&str| self.shows(&format!("{name} has stopped"), &["label"]);
        PARTS.into_iter().filter(there).collect()
    }

    /// To the end of the panel.
    pub fn scroll_down(&mut self) {
        self.ui.wheel_xy(700.0, 400.0, 0.0, -50_000.0);
        self.frame();
    }

    fn rename(&mut self, name: &str) {
        let id = self.ui.state.details.selected[0].clone();
        self.run("concept.update", json!({ "id": id, "name": name }));
    }

    fn select(&mut self, all: &[String]) {
        let all = all.to_vec();
        self.update(|nesso| details::select(nesso, all));
    }
}

#[test]
fn a_part_that_fails_leaves_the_others_working() {
    for (fails, others) in [
        ("One", ["Center", "Any"]),
        ("Any", ["Center", "One"]),
        ("Center", ["One", "Any"]),
    ] {
        for other in others {
            let mut window = with_sections("concept");
            window.rename(fails);
            assert_eq!(window.stopped(), [fails]);
            assert_eq!(window.parts("1 here"), others);
            window.scroll_down();
            window.click(&format!("{other} 1 here"));
            assert!(window.ui.state.details.selected.is_empty(), "{other}");
            assert_eq!(window.ui.state.refused, None);
        }
    }

    let mut window = with_sections("concept");
    window.rename("One");
    window.rename("Any");
    window.rename("Memory");
    assert_eq!(window.stopped(), ["One", "Any"]);
    window.scroll_down();
    window.click("Try again");
    assert_eq!(window.stopped(), ["One"]);
    window.scroll_down();
    window.click("Try again");
    assert_eq!(window.parts("1 here"), ["Center", "One", "Any"]);
}

/// It would share the camera of the view, and move it.
#[test]
fn only_a_view_can_have_a_scene() {
    let mut window = with_sections("concept");
    window.rename("Scene");
    assert_eq!(window.stopped(), ["One", "Any"]);
    assert!(window.shows(plugins::SHOW_ALL, BUTTONS));
    let problem = "ui.scene: only a view can have one, not a section or a list";
    assert!(window.ui.accessibility_json().to_string().contains(problem));
}

#[test]
fn a_section_gets_only_the_records_it_is_about() {
    let mut window = with_sections("map");
    let all = |window: &Window, record_type: &str| -> Vec<String> {
        let all = window.document().list(record_type, &Fields::new()).unwrap();
        all.iter().map(|record| record.id.to_string()).collect()
    };
    let [concepts, relations] = ["concept", "relation"].map(|name| all(&window, name));
    window.select(&[&concepts[..2], &relations[..1]].concat());
    // The view gets everything.
    assert_eq!(window.parts("3 here"), ["Center"]);
    assert_eq!(window.parts("2 here"), ["Any"]);
    assert_eq!(window.parts("1 here"), ["Lines"]);

    window.select(&concepts[..2]);
    window.run("concept.delete", json!({ "id": concepts[0] }));
    assert_eq!(window.parts("1 here"), ["Center", "One", "Any"]);
    window.run("concept.delete", json!({ "id": concepts[1] }));
    assert!(!window.shows("Any", BUTTONS));
    assert!(window.stopped().is_empty());

    // The graph isn't the view that the first goes with.
    window.click_on("list-item", "Graph");
    window.select(&concepts[2..3]);
    assert_eq!(window.parts("1 anywhere"), ["Any"]);
}

#[test]
fn a_closed_section_stays_closed_and_runs_nothing() {
    let mut window = with_sections("concept");
    window.click("One");
    assert_eq!(window.parts("1 here"), ["Center", "Any"]);
    window.rename("One");
    window.press(Key::Escape);
    window.update(|nesso| {
        let another = nesso.details.concepts.last();
        let another = another.map(|concept| concept.id.to_string());
        details::select(nesso, another);
    });
    assert_eq!(window.parts("1 here"), ["Center", "Any"]);
    assert!(window.stopped().is_empty());
    window.click("One");
    assert_eq!(window.parts("1 here"), ["Center", "One", "Any"]);
}

/// The concepts of the map that have this style.
fn styled(window: &Window, style: &str) -> Vec<String> {
    let document = window.document();
    let on = Fields::from([(style.into(), Value::Bool(true))]);
    let nodes = document.list("maps.node", &on).unwrap();
    let names = nodes.iter().map(|node| {
        let membership = document.get(node.reference("membership").unwrap()).unwrap();
        let concept = document.get(membership.reference("concept").unwrap());
        concept.unwrap().text("name").unwrap().to_owned()
    });
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

#[test]
fn a_style_is_given_to_every_selected_concept_in_one_step() {
    let names = ["Forgetting curve", "Spaced repetition", "Working memory"];
    let mut window = Window::scene("explorer");
    let nodes = |window: &Window| {
        let nodes = window.document().list("maps.node", &Fields::new());
        nodes.unwrap().len()
    };
    let places = |window: &Window| names.map(|name| window.place(name));
    let before = places(&window);
    window.click_on("label", names[0]);
    window.shift_click(names[1]);
    window.click("Italic");
    assert_eq!(styled(&window, "italic"), names[..2]);
    // None of them had a saved place.
    assert_eq!(nodes(&window), 3);
    let near = |window: &Window| {
        let now = places(window).into_iter().zip(before);
        now.into_iter().all(|(now, before)| map::near(now, before))
    };
    assert!(near(&window));
    window.shortcut('z');
    assert_eq!(nodes(&window), 0);
    assert!(near(&window));
    window.click("Redo");

    // Some have it: first all get it, then all lose it.
    window.shift_click(names[2]);
    window.click("Italic (only some)");
    assert_eq!(styled(&window, "italic"), names);
    window.click("Bold");
    window.click("Italic");
    assert!(styled(&window, "italic").is_empty());
    assert_eq!(styled(&window, "bold"), names);
    window.shortcut('z');
    assert_eq!(styled(&window, "italic"), names);
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn the_style_command_changes_only_what_it_is_given() {
    let mut window = Window::scene("map");
    let memberships = window.document().list("membership", &Fields::new());
    let membership = memberships.unwrap()[0].id.to_string();
    let look = |window: &Window| {
        let of = Fields::from([("membership".into(), Value::Ref(membership.as_str().into()))]);
        let nodes = window.document().list("maps.node", &of).unwrap();
        let mut fields = nodes[0].fields.clone();
        fields.retain(|name, _| !["membership", "x", "y"].contains(&&**name));
        fields
    };
    let mut style = |look: Json| {
        let mut params = look;
        params["membership"] = json!(membership);
        window.update(|nesso| drop(nesso.run("maps.style", params)));
    };
    style(json!({ "color": "sand", "bold": true }));
    style(json!({ "bold": null, "italic": true }));
    style(json!({ "color": "gold", "italic": null }));
    let refused = window.ui.state.refused.clone().unwrap();
    assert!(refused.contains("color must be neutral, sand"), "{refused}");
    let expected = [
        ("color".into(), Value::Text("sand".into())),
        ("italic".into(), Value::Bool(true)),
    ];
    assert_eq!(look(&window), Fields::from(expected));
}
