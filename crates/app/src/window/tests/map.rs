use super::*;
use nesso_core::Value;
use nesso_host::Sources;
use rune::PointerPress;
use std::sync::Arc;

/// On the empty space of the map.
const EMPTY: (f32, f32) = (420.0, 200.0);

impl Window {
    /// The middle of a concept.
    pub fn place(&self, name: &str) -> (f32, f32) {
        self.find(name, &["label"])
    }

    /// Drags it without letting go.
    pub fn hold(&mut self, name: &str, by: (f32, f32)) -> (f32, f32) {
        self.hold_at(self.place(name), by)
    }

    pub fn hold_at(&mut self, (x, y): (f32, f32), (dx, dy): (f32, f32)) -> (f32, f32) {
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.ui.pointer_move(x + dx, y + dy);
        self.frame();
        (x + dx, y + dy)
    }

    pub fn nodes(&self) -> usize {
        self.count("maps.node")
    }

    pub fn records(&self, type_name: &str, by: Option<(&str, &str)>) -> Vec<Arc<Record>> {
        nesso_host::records(self.document(), type_name, by)
    }

    /// The name of the concept that a `maps.node` is about.
    pub fn name_of(&self, node: &Record) -> &str {
        let document = self.document();
        let membership = document.get(node.reference("membership").unwrap());
        let concept = document.get(membership.unwrap().reference("concept").unwrap());
        concept.unwrap().text("name").unwrap()
    }

    pub fn count(&self, record_type: &str) -> usize {
        self.records(record_type, None).len()
    }

    /// The names of the source, the type, and the target of the selected relation.
    fn relation(&self) -> [&str; 3] {
        let id = &self.ui.state.details.selected[0];
        connections::ends(self.document(), self.document().get(id).unwrap())
    }

    /// The id of a concept.
    pub fn concept(&self, name: &str) -> String {
        let concepts = nesso_host::ordered(self.document(), "concept");
        let concept = concepts.iter().find(|it| it.text("name") == Some(name));
        concept.unwrap().id.to_string()
    }

    pub fn selected(&self) -> Option<&str> {
        let record = self.document().get(self.ui.state.details.selected.first()?);
        record.unwrap().text("name")
    }
}

pub fn near(a: (f32, f32), b: (f32, f32)) -> bool {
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
    window.release(end);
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
    window.release(end);
    assert!(near(window.place("Working memory"), before));
    assert_eq!(window.nodes(), 0);
}

#[test]
fn a_concept_deleted_while_it_is_dragged_leaves_the_map_working() {
    let mut window = Window::scene("explorer");
    window.click_on("label", "Working memory");
    let end = window.hold("Working memory", (20.0, 90.0));
    window.press(Key::Delete);
    window.release(end);
    window.place("Forgetting curve");
    assert_eq!((window.names("concept").len(), window.nodes()), (2, 0));
}

type Focus = fn(&mut Window);

/// What takes the keys from the map, with a concept selected.
pub const ELSEWHERE: [(&str, Focus); 6] = [
    ("a text", |w| w.click_on("multiline-text-input", "Note")),
    ("the menu of a concept", |w| {
        let at = Some(PointerPress { x: 800.0, y: 28.0 });
        w.update(move |nesso| nesso.details.menu = at);
    }),
    ("the menu of a project", |w| {
        w.update(|nesso| {
            let project = nesso.explorer.open.clone().unwrap();
            nesso.explorer.menu = Some((project, PointerPress { x: 140.0, y: 250.0 }));
        });
    }),
    ("the search", |w| w.shortcut('k')),
    ("a question", |w| {
        w.update(|nesso| nesso.question = Some(messages::Question::Unsaved("".into())));
    }),
    ("the color picker", |w| w.open_picker("No color")),
];

#[test]
fn f_shows_everything_unless_something_else_takes_the_keys() {
    let mut window = Window::scene("concept");
    let fitted = window.place("Working memory");
    let zoom = |window: &mut Window| {
        let wheel = rune::WheelEvent::new(0.0, -200.0).at(EMPTY.0, EMPTY.1);
        window.ui.wheel_event(wheel);
        window.frame();
        window.place("Working memory")
    };
    assert!(!near(zoom(&mut window), fitted));
    window.press(Key::Text("f".into()));
    assert!(near(window.place("Working memory"), fitted));
    zoom(&mut window);
    window.click("Show everything");
    assert!(near(window.place("Working memory"), fitted));

    for (name, focus) in ELSEWHERE {
        let mut window = Window::scene("concept");
        let zoomed = zoom(&mut window);
        focus(&mut window);
        window.press(Key::Text("f".into()));
        // Closes what covers the map.
        window.press(Key::Escape);
        assert!(near(window.place("Working memory"), zoomed), "{name}");
    }
}

#[test]
fn the_wheel_does_nothing_during_a_drag() {
    let mut window = Window::scene("explorer");
    let end = window.hold("Working memory", (20.0, 90.0));
    let wheel = rune::WheelEvent::new(0.0, -40.0).at(end.0, end.1);
    window.ui.wheel_event(wheel);
    window.frame();
    window.release(end);
    assert!(near(window.place("Working memory"), end));
}

#[test]
fn a_map_opens_showing_everything() {
    let mut window = Window::scene("explorer");
    let project = window.ui.state.explorer.open.clone();
    // Far from the others, and the camera away from them all.
    let far = window.records("membership", None);
    let place = json!({ "membership": &*far[0].id, "x": 9000, "y": 9000 });
    window.run("maps.move", place);
    window.pull(EMPTY, (EMPTY.0 + 2000.0, EMPTY.1));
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
    let new = |name, n| json!({ "name": name, "id": id(n), "project": project });
    let alpha = json!({ "concept": id(1), "project": project });
    window.run("concept.create", new("Alpha", 1));
    window.run("project.remove-concept", alpha.clone());
    window.run("concept.create", new("Beta", 2));
    window.run("project.add-concept", alpha);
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
    for _ in 0..2 {
        window.click_at(EMPTY);
    }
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
fn a_click_selects_a_relation_or_all_those_of_a_shared_segment() {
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
    assert_eq!(window.ui.state.details.count(), "3 relations");
    // On the line, before its label.
    window.click_at(window.beside("Attention", -56.0, 0.0));
    assert_eq!(window.ui.state.details.count(), "2 relations");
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
    window.release(bent);
    assert!(near(window.place("limits"), (dot.0, dot.1 - up)));
    assert_eq!(window.count("maps.curve"), 1);

    let bend = |window: &mut Window| {
        window.pull(dot, bent);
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
    let relation = window.ui.state.details.selected[0].clone();
    let project = window.ui.state.explorer.open.clone().unwrap();
    let record = window.document().get(&relation).unwrap();
    let [source, target] =
        ["source", "target"].map(|end| record.reference(end).unwrap().to_string());
    let other = window.concept("Attention");

    let bent = window.place("strengthens");
    let ends = json!({ "id": &*relation, "source": target, "target": source });
    window.run("relation.update", ends);
    assert!(near(window.place("strengthens"), bent));

    let ends = json!({ "id": &*relation, "source": other, "target": source });
    window.run("relation.update", ends);
    assert_eq!(window.count("maps.curve"), 1);
    let moved = window.place("strengthens");
    let straight = json!({ "project": &*project, "relation": &*relation, "bend": 0 });
    window.run("maps.bend", straight);
    assert_eq!(window.count("maps.curve"), 0);
    assert!(near(window.place("strengthens"), moved));
}

impl Window {
    /// The dot that connects a selected concept with a short name.
    fn dot(&self, name: &str) -> (f32, f32) {
        self.beside(name, 50.0, -22.0)
    }

    /// So far from the middle of a concept, in points of the plane.
    pub fn beside(&self, name: &str, right: f32, down: f32) -> (f32, f32) {
        let ((x, y), scale) = (self.place(name), scale(self));
        (x + right * scale, y + down * scale)
    }

    pub fn pull(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.hold_at(from, (to.0 - from.0, to.1 - from.1));
        self.release(to);
    }
}

#[test]
fn a_concept_is_connected_by_dragging_its_dot_to_another() {
    let mut window = Window::scene("map");
    let before = window.count("relation");
    window.click_on("label", "Exercise");
    let connect = |window: &mut Window| {
        window.pull(window.dot("Exercise"), window.place("Memory"));
        assert_eq!(window.count("relation"), before + 1);
    };
    connect(&mut window);
    let created = window.ui.state.details.selected.clone();
    // Again selects the one that is there.
    window.click_on("label", "Exercise");
    connect(&mut window);
    assert_eq!(window.ui.state.details.selected, created);
    assert_eq!(window.relation(), ["Exercise", "-", "Memory"]);
    undo(&mut window);
    assert_eq!(window.count("relation"), before);

    // Neither to itself, nor when the drag barely starts, nor after Esc.
    window.click_on("label", "Exercise");
    let (dot, memory) = (window.dot("Exercise"), window.place("Memory"));
    window.pull(dot, window.place("Exercise"));
    window.pull(dot, window.beside("Exercise", 60.0, -30.0));
    window.hold_at(dot, (memory.0 - dot.0, memory.1 - dot.1));
    window.press(Key::Escape);
    window.release(memory);
    assert_eq!(window.count("relation"), before);
    assert_eq!(window.names("concept").len(), 8);
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn a_dot_dragged_to_an_empty_spot_creates_a_connected_concept_in_one_step() {
    let mut window = Window::scene("map");
    let (concepts, relations) = (window.names("concept").len(), window.count("relation"));
    window.click_on("label", "Exercise");
    let spot = window.beside("Exercise", 140.0, 90.0);
    window.pull(window.dot("Exercise"), spot);
    assert!(near(window.place("Untitled"), spot));
    window.write("Running");
    window.press(Key::Enter);
    assert!(near(window.place("Running"), spot));
    assert_eq!(window.count("relation"), relations + 1);
    let created = "Exercise > - > Running".to_owned();
    assert!(connections::relations(&window).contains(&created));
    undo(&mut window);
    undo(&mut window);
    assert_eq!(window.names("concept").len(), concepts);
    assert_eq!(window.count("relation"), relations);
}

#[test]
fn an_end_of_a_relation_is_moved_in_one_step_unless_it_cant_go_there() {
    let mut window = Window::scene("map");
    let before = ["Sleep", "strengthens", "Memory"];
    assert_eq!(window.relation(), before);
    let end = window.beside("Memory", -50.0, 0.0);
    window.pull(end, window.place("Attention"));
    assert_eq!(window.relation(), ["Sleep", "strengthens", "Attention"]);
    undo(&mut window);
    assert_eq!(window.relation(), before);
    // The other end, an empty spot, and where it is already.
    for to in [window.place("Sleep"), EMPTY, window.place("Memory")] {
        window.pull(end, to);
        assert_eq!(window.relation(), before);
        assert_eq!(window.ui.state.refused, None);
    }
    window.pull(window.beside("Sleep", 0.0, -22.0), window.place("Exercise"));
    assert_eq!(window.relation(), ["Exercise", "strengthens", "Memory"]);
}

#[test]
fn in_a_shared_arrow_only_the_end_of_the_branch_is_moved() {
    let mut window = Window::scene("map");
    let branch = window.beside("Exercise", 54.0, 0.0);
    window.click_at(branch);
    let before = ["Exercise", "improves", "Attention"];
    assert_eq!(window.relation(), before);
    let end = window.beside("Exercise", 50.0, 0.0);
    // The same relation is there from Sleep.
    window.pull(end, window.place("Sleep"));
    assert_eq!(window.relation(), before);
    assert_eq!(window.ui.state.refused, None);
    window.pull(end, window.place("Cognitive load"));
    assert_eq!(
        window.relation(),
        ["Cognitive load", "improves", "Attention"]
    );
    undo(&mut window);
    // This moves the plane, from where the branch starts.
    let fork = window.beside("Attention", -130.0, 0.0);
    window.pull(fork, window.place("Memory"));
    assert_eq!(window.relation(), before);
    window.click_at(window.beside("Working memory", -72.0, 0.0));
    let includes = window.relation().map(str::to_owned);
    assert_eq!(includes[1], "includes");
    let fork = window.beside("Memory", 130.0, 0.0);
    window.pull(fork, window.place("Attention"));
    assert_eq!(window.relation(), includes);
}

#[test]
fn a_shared_end_is_moved_for_all_in_one_step_or_for_none() {
    let mut window = Window::scene("map-relations");
    let before = connections::relations(&window);
    let end = window.beside("Memory", 50.0, 0.0);
    // To the other end of one of them, an empty spot, and where it is already.
    for to in ["Episodic memory", "", "Memory"] {
        let to = if to.is_empty() {
            EMPTY
        } else {
            window.place(to)
        };
        window.pull(end, to);
        assert_eq!(connections::relations(&window), before);
        assert_eq!(window.ui.state.refused, None);
    }
    let load = window.place("Cognitive load");
    window.hold_at(end, (load.0 - end.0, load.1 - end.1));
    window.press(Key::Escape);
    window.release(load);
    assert_eq!(connections::relations(&window), before);

    // One of the three is already there.
    let ends = ["Attention", "Episodic memory"].map(|name| window.concept(name));
    let twin = json!({ "source": ends[0], "target": ends[1], "type": "includes" });
    window.run("relation.create", twin);
    window.pull(end, window.place("Attention"));
    assert_eq!(window.ui.state.refused, None);
    undo(&mut window);
    assert_eq!(connections::relations(&window), before);

    window.pull(end, load);
    let moved = |it: &String| it.replace("Memory > includes", "Cognitive load > includes");
    let mut after: Vec<_> = before.iter().map(moved).collect();
    after.sort();
    assert_eq!(connections::relations(&window), after);
    undo(&mut window);
    assert_eq!(connections::relations(&window), before);

    // Those that reach a concept.
    window.click_on("label", "improves");
    window.pull(window.beside("Attention", -50.0, 0.0), load);
    let moved = |it: &String| it.replace("improves > Attention", "improves > Cognitive load");
    let after: Vec<_> = before.iter().map(moved).collect();
    assert_eq!(connections::relations(&window), after);

    // With another relation selected too, it can't be grabbed: the drag moves the plane.
    window.click_on("label", "includes");
    window.shift_click("strengthens");
    window.pull(window.beside("Memory", 50.0, 0.0), load);
    assert_eq!(connections::relations(&window), after);
}

#[test]
fn on_a_short_relation_the_ends_can_be_grabbed_and_the_middle_cant() {
    let mut window = Window::scene("map");
    let middle = window.place("limits");
    window.click_at(middle);
    // Bent by its middle, so it can be there.
    window.pull(middle, (middle.0, middle.1 + 40.0));
    assert_eq!(window.count("maps.curve"), 2);
    undo(&mut window);
    // The two boxes are now about 34 apart. Which of their two relations is above isn't known.
    let load = window.place("Cognitive load");
    window.pull(load, (load.0 - 114.0 * scale(&window), load.1));
    for (right, moved) in [(67.0, false), (52.0, true)] {
        window.pull(
            window.beside("Attention", right, 0.0),
            window.place("Memory"),
        );
        assert_eq!(window.count("maps.curve"), 1);
        assert_eq!(window.relation()[0] == "Memory", moved);
    }
}

#[test]
fn a_concept_that_joins_goes_near_one_it_is_related_to() {
    let mut window = Window::scene("map");
    let project = window.ui.state.explorer.open.clone().unwrap();
    let load = window.concept("Cognitive load");
    let id = "00000000-0000-4000-8000-000000000001";
    window.run("concept.create", json!({ "name": "Stress", "id": id }));
    window.run("relation.create", json!({ "source": id, "target": load }));
    let joins = json!({ "project": project, "concept": id });
    window.run("project.add-concept", joins);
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
pub fn with_view(code: &str) -> Window {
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
        nesso.camera = Rc::default();
        enable(nesso, files);
    });
    window
}

/// In the place of those that were.
pub fn enable(nesso: &mut Nesso, files: Sources) {
    let mut plugins = plugins::none(nesso.camera.clone(), nesso.handlers.clone());
    let Phase::Open(storage) = &mut nesso.phase else {
        panic!("the scene is open");
    };
    plugins.enable(files, storage).unwrap();
    nesso.plugins = Rc::new(plugins);
}

#[test]
fn a_view_that_fails_leaves_the_rest_working() {
    let shown = |window: &Window| window.shows("Try again", BUTTONS);
    let scene =
        |layer: &str| with_view(&format!("return ui.scene({{ layers: [{{ {layer} }}] }});"));
    for wrong in [
        r#"type: "rects", points: [0, 0, NaN, 1]"#,
        r#"type: "rects", points: [0, 0, null, 1]"#,
        r#"type: "rects", points: {}"#,
        r#"type: "rects", points: [], color: "text", border: { color: "none" }"#,
        r##"type: "rects", points: [], color: "#ffd40""##,
        r##"type: "rects", points: [], color: "#ffd€""##,
        r##"type: "rects", points: [], color: { on: "#ffd400" }"##,
        r##"type: "rects", points: [], border: { color: { on: "#ffd400" } }"##,
        r#"type: "texts", points: [], texts: [], color: { on: "gold" }"#,
        r#"type: "texts", points: [], texts: [], color: { on: { on: "sand" } }"#,
        r#"type: "texts", points: [], texts: [], color: {}"#,
        r#"type: "texts", points: [], texts: [], color: ["sand"]"#,
        r#"type: "rects", points: [], color: "text", opacity: 1.1"#,
        r#"type: "curves", points: [], color: "text", opacity: "0.5""#,
        r#"type: "texts", points: [], texts: [], color: "text", opacity: NaN"#,
        r#"type: "rects", points: [], ids: [1]"#,
        r#"type: "rects", points: [], ids: [[]]"#,
        r#"type: "rects", points: [], ids: ["a", ["b", 1]]"#,
        r#"type: "rects", points: [], ids: "a""#,
        // More than Rune passes, which cuts the rest.
        r#"type: "texts", points: [], color: "text", texts: Array(70_000).fill("a")"#,
    ] {
        assert!(shown(&scene(wrong)), "{wrong}");
    }
    for right in [
        r##"type: "rects", points: [], color: "#FFd400", border: { color: "sand" }"##,
        r##"type: "texts", points: [], texts: [], color: { on: "#ffd400" }"##,
        r#"type: "texts", points: [], texts: [], color: { on: "sand" }, bold: true"#,
        r#"type: "rects", points: [], opacity: 0"#,
    ] {
        assert!(!shown(&scene(right)), "{right}");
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
fn a_stored_color_that_is_not_valid_is_drawn_as_none() {
    let mut window = Window::scene("map");
    window.update(|nesso| {
        let maps = include_str!("../../../../../plugins/maps/init.js");
        // Only Maps can write its records, and its command refuses such a color.
        let code = r#"commands.move = () =>
            nesso.apply(nesso.list("maps.node").map(({ id }) => ({ update: id, fields: { color: "gold" } })));"#;
        let files = plugins::bundled().with("init.js", format!("{maps}{code}"));
        enable(nesso, files);
    });
    let membership = &window.records("membership", None)[0];
    let params = json!({ "membership": &*membership.id, "x": 0, "y": 0 });
    window.run("maps.move", params);
    let gold = Fields::from([("color".into(), Value::Text("gold".into()))]);
    let painted = window.document().list("maps.node", &gold).unwrap();
    assert_eq!(painted.len(), window.nodes());
    window.click_on("label", "Memory");
    assert!(window.shows("No color", BUTTONS));
    assert!(!window.shows("Try again", BUTTONS));
}

#[test]
fn an_event_gets_the_id_as_the_view_gave_it() {
    for id in [r#""a""#, r#"["a"]"#, r#"["a","b"]"#, r#""[\"a\"]""#] {
        for event in ["onClick({ id })", "onDrag({ id })"] {
            let mut window = with_view(&format!(
                r#"const layer = {{ type: "rects", points: [0, 0, 900, 900], ids: [{id}] }};
                return ui.scene({{ layers: [layer], {event} {{
                    if (JSON.stringify(id) === JSON.stringify({id})) nesso.run("test.fail");
                }} }});"#
            ));
            if event.starts_with("onClick") {
                window.click_at(EMPTY);
            } else {
                window.pull(EMPTY, (EMPTY.0 + 50.0, EMPTY.1));
            }
            assert!(window.ui.state.refused.is_some(), "{event} {id}");
        }
    }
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

#[test]
fn a_drag_whose_events_fail_is_given_up_at_the_first() {
    let mut window = with_view(
        r#"return ui.scene({
            layers: [{ type: "rects", points: [0, 0, 900, 900], ids: ["a"] }],
            onDrag() { throw new Error("no"); },
        });"#,
    );
    let (x, y) = window.hold_at(EMPTY, (20.0, 0.0));
    let refused = window.ui.state.refused.take();
    assert!(refused.unwrap().starts_with("test: "));
    for i in 1..=5 {
        window.ui.pointer_move(x + i as f32, y);
        window.frame();
    }
    window.release((x + 5.0, y));
    assert_eq!(window.ui.state.refused, None);
    // Nothing stopped, so the next one is tried.
    window.pull(EMPTY, (x, y));
    assert!(window.ui.state.refused.is_some());
}

#[test]
fn a_failed_event_gives_up_the_drag_in_progress() {
    let mut window = Window::scene("explorer");
    window.update(|nesso| {
        let maps = include_str!("../../../../../plugins/maps/init.js");
        let drag = "onDrag({ phase, ...event }) {";
        assert!(maps.contains(drag));
        let fails = format!("{drag} if (event.dx > 50) throw new Error(\"no\");");
        let files = plugins::bundled().with("init.js", maps.replace(drag, &fails));
        enable(nesso, files);
        // Otherwise the map stays as the plugin before this one drew it.
        let concept = nesso.details.concepts[0].id.to_string();
        details::select(nesso, [concept]);
    });
    let names = ["Forgetting curve", "Working memory", "Spaced repetition"];
    let before = names.map(|name| window.place(name));
    // Their places are only in the memory of the script, which starts again.
    let (x, y) = window.hold(names[0], (20.0, 90.0));
    window.ui.pointer_move(x + 60.0, y);
    window.frame();
    assert!(window.ui.state.refused.is_some());
    window.release((x + 60.0, y));
    window.click("Dismiss");
    let are_at = |window: &Window, places: [(f32, f32); 3]| {
        let mut both = names.into_iter().zip(places);
        both.all(|(name, place)| near(window.place(name), place))
    };
    assert!(are_at(&window, before));
    assert_eq!(window.nodes(), 0);
    let end = window.hold(names[0], (20.0, 90.0));
    window.release(end);
    assert!(are_at(&window, [end, before[1], before[2]]));
}
