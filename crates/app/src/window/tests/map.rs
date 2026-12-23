use super::*;
use nesso_host::Sources;

/// On the empty space of the map.
const EMPTY: (f32, f32) = (420.0, 200.0);

impl Window {
    /// The middle of a concept.
    pub fn place(&self, name: &str) -> (f32, f32) {
        let tree = self.ui.accessibility_json();
        find(&tree, name, &["label"]).unwrap_or_else(|| panic!("no {name:?}"))
    }

    /// Drags it without letting go.
    pub fn hold(&mut self, name: &str, by: (f32, f32)) -> (f32, f32) {
        self.hold_at(self.place(name), by)
    }

    fn hold_at(&mut self, (x, y): (f32, f32), (dx, dy): (f32, f32)) -> (f32, f32) {
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.ui.pointer_move(x + dx, y + dy);
        self.frame();
        (x + dx, y + dy)
    }

    fn nodes(&self) -> usize {
        self.count("maps.node")
    }

    fn count(&self, record_type: &str) -> usize {
        let records = self.document().list(record_type, &Fields::new());
        records.unwrap().len()
    }

    /// The names of the source, the type, and the target of the selected relation.
    fn relation(&self) -> [String; 3] {
        let get = |id: &str| self.document().get(id).unwrap();
        let relation = get(self.ui.state.details.selected.as_ref().unwrap());
        let ends = ["source", "type", "target"].map(|end| relation.reference(end).unwrap());
        ends.map(|id| get(id).text("name").unwrap().to_owned())
    }

    pub fn selected(&self) -> Option<&str> {
        let record = self
            .document()
            .get(self.ui.state.details.selected.as_ref()?);
        record.unwrap().text("name")
    }
}

fn near(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 1.0 && (a.1 - b.1).abs() < 1.0
}

#[test]
fn a_click_selects_a_concept_or_goes_back_to_the_project() {
    let mut window = Window::scene("explorer");
    window.click_on("label", "Working memory");
    assert_eq!(window.selected(), Some("Working memory"));
    window.click_at(EMPTY);
    assert_eq!(window.selected(), None);
    // The keys follow the click, even from a text.
    window.click_on("multiline-text-input", "Note");
    window.click_on("label", "Working memory");
    window.press(Key::Delete);
    assert_eq!(window.names("concept").len(), 2);
}

#[test]
fn a_concept_is_moved_in_one_step_that_saves_the_other_places_too() {
    let mut window = Window::scene("explorer");
    let names = ["Forgetting curve", "Working memory", "Spaced repetition"];
    let before = names.map(|name| window.place(name));
    let end = window.hold(names[0], (20.0, 90.0));
    assert!(near(window.place(names[0]), end));
    assert_eq!(window.nodes(), 0);
    window.ui.pointer_up(end.0, end.1);
    window.frame();
    assert_eq!(window.nodes(), 3);
    let after = [end, before[1], before[2]];
    let places = |window: &Window| names.map(|name| window.place(name));
    assert!((0..3).all(|i| near(places(&window)[i], after[i])));

    undo(&mut window);
    assert_eq!(window.nodes(), 0);
    assert!((0..3).all(|i| near(places(&window)[i], before[i])));
}

#[test]
fn escape_gives_up_a_drag() {
    let mut window = Window::scene("explorer");
    let before = window.place("Working memory");
    let end = window.hold("Working memory", (20.0, 90.0));
    window.press(Key::Escape);
    assert!(near(window.place("Working memory"), before));
    window.ui.pointer_up(end.0, end.1);
    window.frame();
    assert!(near(window.place("Working memory"), before));
    assert_eq!(window.nodes(), 0);
}

#[test]
fn a_concept_deleted_while_it_is_dragged_leaves_the_map_working() {
    let mut window = Window::scene("explorer");
    window.click_on("label", "Working memory");
    let end = window.hold("Working memory", (20.0, 90.0));
    window.press(Key::Delete);
    window.ui.pointer_up(end.0, end.1);
    window.frame();
    window.place("Forgetting curve");
    assert_eq!((window.names("concept").len(), window.nodes()), (2, 0));
}

#[test]
fn the_wheel_does_nothing_during_a_drag() {
    let mut window = Window::scene("explorer");
    let end = window.hold("Working memory", (20.0, 90.0));
    let wheel = rune::WheelEvent::new(0.0, -40.0).at(end.0, end.1);
    window.ui.wheel_event(wheel);
    window.frame();
    window.ui.pointer_up(end.0, end.1);
    window.frame();
    assert!(near(window.place("Working memory"), end));
}

#[test]
fn a_map_opens_showing_everything() {
    let mut window = Window::scene("explorer");
    let project = window.ui.state.explorer.open.clone();
    // Far from the others, and the camera away from them all.
    window.update(|nesso| {
        let document = nesso.document().unwrap();
        let far = document.list("membership", &Fields::new()).unwrap();
        let place = json!({ "membership": &*far[0].id, "x": 9000, "y": 9000 });
        nesso.run("maps.move", place).unwrap();
    });
    window.ui.pointer_move(EMPTY.0, EMPTY.1);
    window.ui.pointer_down(EMPTY.0, EMPTY.1);
    window.ui.pointer_move(EMPTY.0 + 2000.0, EMPTY.1);
    window.ui.pointer_up(EMPTY.0 + 2000.0, EMPTY.1);
    window.update(|nesso| details::go(nesso, None, None));
    window.update(|nesso| details::go(nesso, project, None));
    for name in ["Forgetting curve", "Working memory", "Spaced repetition"] {
        let (x, y) = window.place(name);
        assert!((260.0..640.0).contains(&x) && (40.0..640.0).contains(&y));
    }
}

#[test]
fn a_concept_that_comes_back_is_not_put_on_another() {
    let mut window = Window::scene("project-empty");
    let project = window.ui.state.explorer.open.clone().unwrap();
    let id = |n: u8| format!("00000000-0000-4000-8000-00000000000{n}");
    let change = |window: &mut Window, command: &'static str, mut params: serde_json::Value| {
        params["project"] = json!(project);
        window.update(move |nesso| drop(nesso.run(command, params).unwrap()));
    };
    let alpha = json!({ "concept": id(1) });
    change(
        &mut window,
        "concept.create",
        json!({ "name": "Alpha", "id": id(1) }),
    );
    change(&mut window, "project.remove-concept", alpha.clone());
    change(
        &mut window,
        "concept.create",
        json!({ "name": "Beta", "id": id(2) }),
    );
    change(&mut window, "project.add-concept", alpha);
    assert!(!near(window.place("Alpha"), window.place("Beta")));
}

#[test]
fn a_new_concept_finds_a_free_place_and_moves_no_other() {
    let mut window = Window::scene("explorer");
    // Wherever the camera is.
    let from_memory = |window: &Window, name| {
        let ((x, y), (left, top)) = (window.place(name), window.place("Working memory"));
        (x - left, y - top)
    };
    let mut before = vec![("Spaced repetition", (0.0, 0.0))];
    before[0].1 = from_memory(&window, before[0].0);
    for name in ["Attention", "Sleep"] {
        window.click("New concept");
        window.write(name);
        window.press(Key::Enter);
        let (x, y) = window.place(name);
        assert!((260.0..580.0).contains(&x) && (40.0..640.0).contains(&y));
        let place = from_memory(&window, name);
        for (other, at) in &before {
            assert!(near(from_memory(&window, other), *at), "{other}");
            let apart = (place.0 - at.0).abs() > 50.0 || (place.1 - at.1).abs() > 20.0;
            assert!(apart, "{name} is on {other}");
        }
        before.push((name, place));
    }
}

#[test]
fn a_double_click_creates_a_concept_there_in_one_step() {
    let mut window = Window::scene("project-empty");
    let (x, y) = EMPTY;
    window.ui.pointer_move(x, y);
    for _ in 0..2 {
        window.ui.pointer_down(x, y);
        window.ui.pointer_up(x, y);
    }
    window.frame();
    assert!(near(window.place("Untitled"), EMPTY));
    window.write("Cell");
    window.press(Key::Enter);
    assert!(near(window.place("Cell"), EMPTY));
    assert_eq!(window.nodes(), 1);
    undo(&mut window);
    undo(&mut window);
    assert_eq!((window.names("concept").len(), window.nodes()), (3, 0));
}

/// How much larger than on the plane things are in the scene "map".
fn scale(window: &Window) -> f32 {
    (window.place("Exercise").1 - window.place("Sleep").1) / 90.0
}

#[test]
fn a_click_selects_a_relation_but_not_what_several_share() {
    let mut window = Window::scene("map");
    // On the lines, because the type of the selected one can cover the other's.
    for relation in [
        ["Cognitive load", "tires", "Attention"],
        ["Attention", "limits", "Cognitive load"],
    ] {
        let (x, y) = window.place(relation[1]);
        window.click_at((x + 40.0 * scale(&window), y));
        assert_eq!(window.relation(), relation);
    }
    window.click_on("label", "includes");
    assert_eq!(window.relation()[1], "limits");
    // Its branch, just after the box.
    let (x, y) = window.place("Exercise");
    window.click_at((x + 54.0 * scale(&window), y));
    assert_eq!(window.relation(), ["Exercise", "improves", "Attention"]);
}

#[test]
fn a_relation_follows_its_concepts_while_they_are_dragged() {
    let mut window = Window::scene("map");
    let (x, y) = window.place("tires");
    window.hold("Cognitive load", (30.0, 0.0));
    assert!(near(window.place("tires"), (x + 15.0, y)));
}

#[test]
fn a_relation_is_bent_in_one_step_and_a_double_click_straightens_it() {
    let mut window = Window::scene("map");
    // The dot takes the place of the type, which goes over it.
    let dot = window.place("limits");
    window.click_on("label", "limits");
    let up = 18.0 * scale(&window);
    assert!(near(window.place("limits"), (dot.0, dot.1 - up)));

    let bent = (dot.0, dot.1 + 80.0);
    window.hold_at(dot, (0.0, 80.0));
    assert!(near(window.place("limits"), (bent.0, bent.1 - up)));
    window.press(Key::Escape);
    window.ui.pointer_up(bent.0, bent.1);
    window.frame();
    assert!(near(window.place("limits"), (dot.0, dot.1 - up)));
    assert_eq!(window.count("maps.curve"), 1);

    let bend = |window: &mut Window| {
        window.hold_at(dot, (0.0, 80.0));
        window.ui.pointer_up(bent.0, bent.1);
        window.frame();
        assert!(near(window.place("limits"), (bent.0, bent.1 - up)));
        assert_eq!(window.count("maps.curve"), 2);
    };
    bend(&mut window);
    undo(&mut window);
    assert_eq!(window.count("maps.curve"), 1);
    bend(&mut window);
    window.click_at(bent);
    assert_eq!(window.count("maps.curve"), 2);
    window.click_at(bent);
    assert_eq!(window.count("maps.curve"), 1);
    assert!(near(window.place("limits"), (dot.0, dot.1 - up)));

    // The first click puts the dot under the pointer: the second isn't a double click on it.
    let bent = window.place("strengthens");
    for _ in 0..2 {
        window.click_at(bent);
    }
    assert_eq!(window.relation()[1], "strengthens");
    assert_eq!(window.count("maps.curve"), 1);
}

#[test]
fn a_bend_survives_inverting_a_relation_but_not_moving_it() {
    let mut window = Window::scene("map");
    let relation = window.ui.state.details.selected.clone().unwrap();
    let project = window.ui.state.explorer.open.clone().unwrap();
    let record = window.document().get(&relation).unwrap();
    let [source, target] =
        ["source", "target"].map(|end| record.reference(end).unwrap().to_string());
    let concepts = nesso_host::ordered(window.document(), "concept");
    let other = concepts
        .iter()
        .find(|c| c.text("name") == Some("Attention"));
    let other = other.unwrap().id.to_string();
    let change = |window: &mut Window, command: &'static str, params| {
        window.update(move |nesso| drop(nesso.run(command, params).unwrap()));
    };

    let bent = window.place("strengthens");
    let ends = json!({ "id": &*relation, "source": target, "target": source });
    change(&mut window, "relation.update", ends);
    assert!(near(window.place("strengthens"), bent));

    let ends = json!({ "id": &*relation, "source": other, "target": source });
    change(&mut window, "relation.update", ends);
    assert_eq!(window.count("maps.curve"), 1);
    let moved = window.place("strengthens");
    let straight = json!({ "project": &*project, "relation": &*relation, "bend": 0 });
    change(&mut window, "maps.bend", straight);
    assert_eq!(window.count("maps.curve"), 0);
    assert!(near(window.place("strengthens"), moved));
}

#[test]
fn a_concept_that_joins_goes_near_one_it_is_related_to() {
    let mut window = Window::scene("map");
    let project = window.ui.state.explorer.open.clone().unwrap();
    let concepts = nesso_host::ordered(window.document(), "concept");
    let load = concepts
        .iter()
        .find(|c| c.text("name") == Some("Cognitive load"));
    let load = load.unwrap().id.to_string();
    let id = "00000000-0000-4000-8000-000000000001";
    window.update(move |nesso| {
        let mut run = |command, params| drop(nesso.run(command, params).unwrap());
        run("concept.create", json!({ "name": "Stress", "id": id }));
        run("relation.create", json!({ "source": id, "target": load }));
        run(
            "project.add-concept",
            json!({ "project": project, "concept": id }),
        );
    });
    // On its right, while the grid is under all the others.
    let (stress, load) = (window.place("Stress"), window.place("Cognitive load"));
    let right = (stress.0 - load.0) / scale(&window);
    assert!(
        (stress.1 - load.1).abs() < 1.0 && (200.0..260.0).contains(&right),
        "{right}"
    );
}

#[test]
fn a_concept_joins_near_the_one_it_is_connected_to_and_in_view() {
    let mut window = Window::scene("map");
    let concepts = window.ui.state.details.concepts.clone();
    let id = "00000000-0000-4000-8000-000000000001";
    window.update(move |nesso| {
        nesso.run("concept.create", json!({ "name": "Stress", "id": id }));
        // It is related to all the others too.
        for concept in concepts {
            if concept.text("name") == Some("Cognitive load") {
                details::select(nesso, Some(concept.id.to_string()));
            } else {
                let ends = json!({ "source": &*concept.id, "target": id });
                nesso.run("relation.create", ends).unwrap();
            }
        }
    });
    // The free spot on the right goes out of the window.
    let (x, y) = window.hold_at(EMPTY, (90.0, 0.0));
    window.ui.pointer_up(x, y);
    window.shortcut('l');
    window.write("stress");
    window.press(Key::Enter);
    let (stress, load) = (window.place("Stress"), window.place("Cognitive load"));
    assert!((stress.1 - load.1).abs() < 1.0, "{stress:?} {load:?}");
    // The panel starts at 580.
    assert!(load.0 < stress.0 && stress.0 < 540.0, "{stress:?}");
}

/// A plugin in the place of the map, with this code in its view.
fn with_view(code: &str) -> Window {
    let mut window = Window::scene("concept");
    let package = json!({ "nesso": {
        "api": "0.1",
        "id": "test",
        "commands": { "fail": { "label": "Fail" } },
        "views": { "view": { "label": "Test" } },
    } });
    let code = format!(
        r#"const [ui, nesso] = [require("@rune/ui"), require("nesso")];
        const fail = () => {{ throw new Error("no") }};
        module.exports = {{ commands: {{ fail }}, views: {{ view() {{ {code} }} }} }};"#
    );
    let files = Sources::new()
        .with("package.json", package.to_string())
        .with("init.js", code);
    window.update(move |nesso| {
        let mut plugins = plugins::none();
        let Phase::Open(storage) = &mut nesso.phase else {
            panic!("the scene is open");
        };
        plugins.enable(files, storage).unwrap();
        nesso.plugins = Rc::new(plugins);
    });
    window
}

#[test]
fn a_view_that_fails_leaves_the_rest_working() {
    let shown = |window: &Window| middle(&window.ui.accessibility_json(), "Try again").is_some();
    let scene =
        |layer: &str| with_view(&format!("return ui.scene({{ layers: [{{ {layer} }}] }});"));
    for wrong in [
        r#"type: "rects", points: [0, 0, NaN, 1]"#,
        r#"type: "rects", points: [0, 0, null, 1]"#,
        r#"type: "rects", points: {}"#,
        r#"type: "rects", points: [], color: "text", border: { color: "none" }"#,
        // More than Rune passes, which cuts the rest.
        r#"type: "texts", points: [], color: "text", texts: Array(70_000).fill("a")"#,
    ] {
        assert!(shown(&scene(wrong)), "{wrong}");
    }
    // Points count as one value.
    assert!(!shown(&scene(
        r#"type: "rects", points: Array(70_000).fill(1)"#
    )));
    let mut window = with_view(r#"return ui.scene({ layers: [{ type: "circles" }] });"#);
    assert!(shown(&window));
    window.click("Try again");
    assert!(shown(&window));
    window.click("New concept");
    assert_eq!(window.names("concept").len(), 4);
}

#[test]
fn an_event_stops_at_what_is_refused() {
    let mut window = with_view(
        r#"return ui.scene({ layers: [], onClick() { nesso.run("test.fail"); nesso.select([]); } });"#,
    );
    window.click_at(EMPTY);
    assert!(window.ui.state.refused.is_some());
    assert_eq!(window.selected(), Some("Forgetting curve"));
}
