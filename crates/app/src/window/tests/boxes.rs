//! The boxes around concepts that are near each other on the map.

use super::connections::relations;
use super::map::{ELSEWHERE, enable, near, with_view};
use super::*;
use nesso_host::Sources;

const BUTTON: &str = "Boxes around nearby concepts";
const INSIDE: [&str; 3] = ["Working memory", "Episodic memory", "Semantic memory"];

impl Window {
    /// Of the scene "map-boxes", between the panels at their narrowest.
    fn boxes() -> Self {
        let mut window = Self::scene("map-boxes");
        window.update(|nesso| {
            nesso.sidebar.set_width(200.0);
            nesso.details.pane.set_width(200.0);
        });
        window.click("Show everything");
        window
    }

    /// The empty part of the box, between two of its concepts.
    fn gap(&self) -> (f32, f32) {
        self.beside("Episodic memory", 0.0, -30.0)
    }

    /// The top right corner of the box, whose widest concept is the last.
    fn box_dot(&self) -> (f32, f32) {
        let (x, _) = self.beside(INSIDE[2], 84.0, 0.0);
        let (_, y) = self.beside(INSIDE[0], 0.0, -34.0);
        (x, y)
    }

    fn pull_box(&mut self, to: (f32, f32)) {
        self.press(Key::Escape);
        self.click_at(self.gap());
        self.pull(self.box_dot(), to);
    }

    fn inside(&self) -> [(f32, f32); 3] {
        INSIDE.map(|name| self.place(name))
    }

    fn is_boxed(&mut self) -> bool {
        self.press(Key::Escape);
        self.click_at(self.gap());
        let boxed = self.counted() == "3 concepts";
        self.press(Key::Escape);
        boxed
    }
}

#[test]
fn a_box_is_around_neighbors_related_to_the_same_concept_in_the_same_way() {
    let mut window = Window::scene("map-boxes");
    let package = json!({ "nesso": {
        "api": "0.1",
        "id": "test",
        "commands": { "enclose": {
            "label": "Enclose",
            "params": { "map": "text" },
        } },
    } });
    let code = r#"const { enclose } = require("./boxes.js");
        module.exports = { commands: { enclose({ map }) {
            const { places, relations } = JSON.parse(map);
            const at = ([id, x, y]) => ({ id, x, y, w: 100, h: 44 });
            const nodes = [["A", 0, 0], ...places].map(at);
            const node = (id) => nodes.find((n) => n.id === id);
            const read = (id) => {
                const [a, type, b, bend] = id.split(" ");
                const kind = type === "-" ? undefined : type;
                return { id, a: node(a), b: node(b), type: kind, bend: Number(bend ?? 0) };
            };
            const drawn = enclose(nodes, relations.map(read));
            const arrows = drawn.relations.filter(({ ids }) => ids);
            return {
                boxes: drawn.boxes.map(({ x, y, w, h }) => [x, y, w, h]),
                arrows: arrows.map(({ a, type, b }) => `${a.id} ${type ?? "-"} ${b.id}`),
                hidden: relations.length - drawn.relations.length + arrows.length,
            };
        } } };"#;
    window.update(move |nesso| {
        let files = Sources::new()
            .with("package.json", package.to_string())
            .with(
                "boxes.js",
                include_str!("../../../../../plugins/maps/boxes.js"),
            )
            .with("init.js", code);
        enable(nesso, files);
    });
    let mut enclose = |places: Json, relations: &[&str]| {
        let map = json!({ "places": places, "relations": relations });
        let params = json!({ "map": map.to_string() });
        window.ui.state.run("test.enclose", params).unwrap()
    };

    let out = ["A t X", "A t Y", "A t Z"];
    let two = json!([["X", 300, 0], ["Y", 300, 72]]);
    let drawn = enclose(two.clone(), &out[..2]);
    let expected = json!({ "boxes": [[288, -12, 124, 140]], "arrows": ["A t X,Y"], "hidden": 2 });
    assert_eq!(drawn, expected);
    let row = json!([["X", 300, 0], ["Y", 300, 60], ["Z", 300, 120]]);
    let pairs = json!([["B", 0, 60], ["X", 300, 0], ["Y", 300, 60]]);
    let cases: &[(&str, Json, &[&str], &[&str])] = &[
        (
            "too far",
            json!([["X", 300, 0], ["Y", 300, 72.5]]),
            &out[..2],
            &[],
        ),
        (
            "near by a corner",
            json!([["X", 300, 0], ["Y", 420, 63]]),
            &out[..2],
            &["A t X,Y"],
        ),
        (
            "far by a corner",
            json!([["X", 300, 0], ["Y", 420, 65]]),
            &out[..2],
            &[],
        ),
        (
            "overlapping",
            json!([["X", 300, 0], ["Y", 320, 10]]),
            &out[..2],
            &["A t X,Y"],
        ),
        ("a chain", row.clone(), &out, &["A t X,Y,Z"]),
        ("without its middle", row.clone(), &[out[0], out[2]], &[]),
        ("to one", two.clone(), &["X t A", "Y t A"], &["X,Y t A"]),
        (
            "in both directions",
            two.clone(),
            &["A t X", "X t A", "A t Y", "Y t A"],
            &["A t X,Y", "X,Y t A"],
        ),
        (
            "in different directions",
            two.clone(),
            &["A t X", "Y t A"],
            &[],
        ),
        (
            "for two reasons",
            two.clone(),
            &["A t X", "A t Y", "A u X", "A u Y"],
            &["A t X,Y", "A u X,Y"],
        ),
        ("of different types", two.clone(), &["A t X", "A u Y"], &[]),
        (
            "without a type",
            two.clone(),
            &["A - X", "A - Y"],
            &["A - X,Y"],
        ),
        ("with and without", two.clone(), &["A - X", "A t Y"], &[]),
        ("bent", two.clone(), &["A t X", "A t Y 0.2"], &[]),
        (
            "over another",
            json!([["X", 300, 0], ["Y", 300, 60], ["Z", 410, 30]]),
            &out[..2],
            &[],
        ),
        (
            "beside another",
            json!([["X", 300, 0], ["Y", 300, 60], ["Z", 413, 30]]),
            &out[..2],
            &["A t X,Y"],
        ),
        (
            "over what they go to",
            json!([["X", 110, 0], ["Y", 110, 60]]),
            &out[..2],
            &[],
        ),
        (
            "the largest",
            row.clone(),
            &["A t X", "A t Y", "A u X", "A u Y", "A u Z"],
            &["A u X,Y,Z"],
        ),
        (
            "a relation in two",
            pairs,
            &["A t X", "A t Y", "B t Y"],
            &["A t X,Y"],
        ),
    ];
    for (name, places, relations, arrows) in cases {
        let mut drawn = enclose(places.clone(), relations);
        let drawn = drawn["arrows"].as_array_mut().unwrap();
        drawn.sort_by_key(|arrow| arrow.to_string());
        assert_eq!(drawn, arrows, "{name}");
    }
}

#[test]
fn a_click_on_a_box_selects_its_concepts() {
    let mut window = Window::boxes();
    let (x, y) = window.gap();
    window.ui.secondary_down(x, y);
    window.ui.secondary_up(x, y);
    window.frame();
    assert_eq!(window.counted(), "");
    // The second click neither creates a concept nor opens anything.
    for _ in 0..2 {
        window.click_at(window.gap());
        assert_eq!(window.counted(), "3 concepts");
    }
    assert_eq!(window.names("concept").len(), 8);
    window.click_on("label", "Memory");
    for counted in ["4 concepts", "1 concept"] {
        window.shift(true);
        window.click_at(window.gap());
        window.shift(false);
        assert_eq!(window.counted(), counted);
    }
    window.click_on("label", INSIDE[0]);
    assert_eq!(window.selected(), Some(INSIDE[0]));
}

#[test]
fn a_dragged_box_moves_its_concepts_in_one_step() {
    let mut window = Window::boxes();
    let (before, memory) = (window.inside(), window.place("Memory"));
    let moved = |window: &Window, by: (f32, f32)| {
        let after = window.inside();
        (0..3).all(|i| near(after[i], (before[i].0 + by.0, before[i].1 + by.1)))
    };
    let end = window.hold_at(window.gap(), (0.0, -20.0));
    assert!(moved(&window, (0.0, -20.0)));
    window.press(Key::Escape);
    window.release(end);
    assert!(moved(&window, (0.0, 0.0)));

    // Over Memory there is no box, but the drag goes on.
    let from = window.gap();
    let (x, y) = window.hold_at(from, (memory.0 - from.0, 0.0));
    window.release((x, y));
    assert!(moved(&window, (memory.0 - from.0, 0.0)));
    assert!(near(window.place("Memory"), memory));
    assert!(!window.is_boxed());
    undo(&mut window);
    assert!(moved(&window, (0.0, 0.0)));
    assert!(window.is_boxed());

    // With all of them selected, also the others.
    window.click_at(window.gap());
    window.shift_click("Memory");
    let end = window.hold_at(window.gap(), (0.0, -20.0));
    window.release(end);
    assert!(moved(&window, (0.0, -20.0)));
    assert!(near(window.place("Memory"), (memory.0, memory.1 - 20.0)));
    undo(&mut window);

    // With Shift too: as on a concept, the rectangle starts only on the empty space.
    window.press(Key::Escape);
    window.shift(true);
    let end = window.hold_at(window.gap(), (0.0, -20.0));
    window.release(end);
    window.shift(false);
    assert!(moved(&window, (0.0, -20.0)));
    assert!(near(window.place("Memory"), memory));
}

#[test]
fn a_box_closes_and_opens_while_a_concept_is_dragged() {
    let mut window = Window::boxes();
    let down = window.place("Muscle memory").1 - window.place(INSIDE[2]).1;
    let end = window.hold("Muscle memory", (0.0, -down / 4.0));
    window.release(end);
    window.click_at(window.beside(INSIDE[2], 0.0, 30.0));
    assert_eq!(window.counted(), "4 concepts");
    window.press(Key::Escape);
    let end = window.hold(INSIDE[1], (0.0, down * 2.0));
    window.release(end);
    window.click_at(window.beside(INSIDE[0], 0.0, -28.0));
    assert_eq!(window.counted(), "");
}

#[test]
fn the_arrow_of_a_box_stands_for_its_relations() {
    let mut window = Window::boxes();
    let before = relations(&window);
    let change = |from: &str, to: &str| {
        let changed = before.iter().map(|it| it.replace(from, to));
        let mut changed: Vec<_> = changed.collect();
        changed.sort();
        changed
    };
    window.click_on("label", "helps");
    assert_eq!(window.counted(), "3 relations");
    // Its outer end, with a dot; there is none at the box.
    let end = window.beside("Recall", 0.0, 22.0);
    window.pull(end, window.place("Exercise"));
    assert_eq!(relations(&window), change("> Recall", "> Exercise"));
    undo(&mut window);
    assert_eq!(relations(&window), before);
    window.pull(end, window.place(INSIDE[0]));
    assert_eq!(relations(&window), before);
    assert_eq!(window.ui.state.refused, None);

    window.click_on("text-input", "Type");
    window.shortcut('a');
    window.write("feeds");
    window.press(Key::Enter);
    assert_eq!(relations(&window), change("helps", "feeds"));
    undo(&mut window);
    window.click("Invert");
    let inverted = |it: &&String| it.starts_with("Recall > helps > ");
    assert_eq!(relations(&window).iter().filter(inverted).count(), 3);
    assert_eq!(relations(&window).len(), before.len());
    undo(&mut window);
    assert_eq!(relations(&window), before);
    window.click_on("label", "helps");
    window.press(Key::Delete);
    assert_eq!(relations(&window).len(), before.len() - 3);
    undo(&mut window);
    assert_eq!(relations(&window), before);
}

#[test]
fn a_shared_arrow_branches_to_a_box() {
    let mut window = Window::boxes();
    let before = relations(&window);
    window.click_on("label", "includes");
    assert_eq!(window.counted(), "4 relations");
    window.pull(window.beside("Memory", 50.0, 0.0), window.place("Sleep"));
    let moved = before
        .iter()
        .map(|it| it.replace("Memory > includes", "Sleep > includes"));
    let mut moved: Vec<_> = moved.collect();
    moved.sort();
    assert_eq!(relations(&window), moved);
    undo(&mut window);

    let branch = window.beside(INSIDE[1], -85.0, 0.0);
    window.press(Key::Escape);
    window.click_at(branch);
    assert_eq!(window.counted(), "3 relations");
    // The end at the box isn't moved.
    window.pull(branch, window.place("Sleep"));
    assert_eq!(relations(&window), before);
    window.click_at(window.beside("Muscle memory", -68.0, 0.0));
    assert_eq!(window.counted(), "1 relation");
}

#[test]
fn the_dot_of_a_box_connects_all_its_concepts_in_one_step() {
    let mut window = Window::boxes();
    let before = relations(&window);
    let connected = |to: &str| {
        let created = INSIDE.map(|name| format!("{name} > - > {to}"));
        let mut all = [before.clone(), created.to_vec()].concat();
        all.sort();
        all
    };
    // The second time they are there, and are only selected.
    for _ in 0..2 {
        window.pull_box(window.place("Sleep"));
        assert_eq!(relations(&window), connected("Sleep"));
        assert_eq!(window.counted(), "3 relations");
    }
    undo(&mut window);
    assert_eq!(relations(&window), before);

    let spot = window.beside("Recall", 0.0, -90.0);
    window.pull_box(spot);
    assert!(near(window.place("Untitled"), spot));
    window.write("Learning");
    window.press(Key::Enter);
    assert_eq!(relations(&window), connected("Learning"));
    undo(&mut window);
    undo(&mut window);
    assert_eq!(relations(&window), before);
    assert_eq!(window.names("concept").len(), 8);
}

#[test]
fn the_dot_of_a_box_does_nothing_on_its_concepts_on_another_box_or_after_esc() {
    let mut window = Window::boxes();
    let (dot, gap) = (window.box_dot(), window.gap());
    let (sleep, exercise) = (window.place("Sleep"), window.place("Exercise"));
    let other = window.beside("Exercise", 0.0, -58.0);
    // Near enough to Sleep for a box around the two.
    window.pull(exercise, window.beside("Exercise", 0.0, -25.0));
    window.click_at(other);
    assert_eq!(window.counted(), "2 concepts");
    window.press(Key::Escape);
    window.click_at(gap);
    let before = window.count("relation");
    for to in [window.place(INSIDE[1]), gap, other] {
        window.pull(dot, to);
        assert_eq!(window.counted(), "3 concepts");
    }
    window.hold_at(dot, (sleep.0 - dot.0, sleep.1 - dot.1));
    window.press(Key::Escape);
    window.release(sleep);
    // Without one of its concepts there is no dot.
    window.shift_click(INSIDE[0]);
    assert_eq!(window.counted(), "2 concepts");
    window.pull(dot, sleep);
    assert_eq!(window.count("relation"), before);
    assert_eq!(window.names("concept").len(), 8);
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn a_concept_is_connected_to_one_in_a_box_or_to_all_in_one_step() {
    let mut window = Window::boxes();
    let before = window.count("relation");
    let pull = |window: &mut Window, from: &str, to| {
        window.click_on("label", from);
        window.pull(window.beside(from, 50.0, -22.0), to);
        window.count("relation") - before
    };
    let inside = window.place(INSIDE[1]);
    assert_eq!(pull(&mut window, "Sleep", inside), 1);
    let gap = window.gap();
    // The one that is there is selected with the new ones.
    assert_eq!(pull(&mut window, "Sleep", gap), 3);
    assert_eq!(window.counted(), "3 relations");
    for name in INSIDE {
        assert!(relations(&window).contains(&format!("Sleep > - > {name}")));
    }
    undo(&mut window);
    assert_eq!(window.count("relation"), before + 1);
    // Not to the box it is in.
    window.click_on("label", INSIDE[2]);
    window.pull(window.beside(INSIDE[2], 72.0, -22.0), gap);
    assert_eq!(window.count("relation"), before + 1);
    assert_eq!(window.names("concept").len(), 8);
}

#[test]
fn g_hides_the_boxes_unless_something_else_takes_the_keys() {
    let g = || Key::Text("g".into());
    let mut window = Window::boxes();
    assert!(window.is_boxed());
    window.press(g());
    assert!(!window.is_boxed());
    window.click(BUTTON);
    assert!(window.is_boxed());
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    for (mods, key) in [
        (command(), g()),
        (command(), Key::Command('g')),
        (shift, g()),
    ] {
        window.press_with(mods, key);
        assert!(window.is_boxed());
    }
    // On the graph there is no button; then the map comes back as it was.
    let project = window.ui.state.explorer.open.clone();
    window.open_graph();
    window.press(g());
    window.update(|nesso| details::go(nesso, project, None));
    window.click("Show everything");
    assert!(window.is_boxed());
    window.press(g());
    assert!(!window.is_boxed());

    for (name, focus) in ELSEWHERE {
        let mut window = Window::boxes();
        window.click_on("label", "Sleep");
        focus(&mut window);
        window.press(g());
        // Closes what covers the map.
        window.press(Key::Escape);
        assert!(window.is_boxed(), "{name}");
    }
}

#[test]
fn a_shortcut_that_is_not_a_letter_or_is_taken_leaves_the_app_working() {
    let button = |shortcut: &str| {
        with_view(&format!(
            r#"return ui.scene({{ layers: [] }}, [ui.button({{ icon: "group", label: "Test",
                pressed: false, shortcut: {shortcut}, onPress() {{ nesso.run("test.fail"); }} }})]);"#
        ))
    };
    for wrong in [r#""GG""#, r#""""#, r#""é""#, r#""Mod+G""#, "1", r#""1""#] {
        assert!(button(wrong).shows("Try again", BUTTONS), "{wrong}");
    }
    for (shortcut, pressed) in [(r#""x""#, true), ("undefined", false), (r#""F""#, false)] {
        let mut window = button(shortcut);
        assert!(window.shows("Test", BUTTONS), "{shortcut}");
        for key in ["x", "f"] {
            window.press(Key::Text(key.into()));
        }
        assert_eq!(window.ui.state.refused.is_some(), pressed, "{shortcut}");
    }
}

#[test]
fn a_shortcut_ends_with_the_button_that_has_it() {
    let mut window = with_view(
        r#"const button = (shortcut, onPress) =>
            ui.button({ icon: "group", label: "Test", pressed: false, shortcut, onPress });
        button("y", () => nesso.run("test.fail"));
        const pressed = module.exports.pressed;
        return ui.scene({ layers: [] }, [button(pressed ? undefined : "x", () => {
            if (pressed) nesso.run("test.fail");
            module.exports.pressed = true;
        })]);"#,
    );
    // The first isn't on screen, and the other loses its letter when it is pressed.
    for key in ["y", "x", "x"] {
        window.press(Key::Text(key.into()));
        assert_eq!(window.ui.state.refused, None, "{key}");
    }
    window.click("Test");
    assert!(window.ui.state.refused.is_some());
}

#[test]
fn a_click_takes_a_line_before_what_is_under_it_but_not_over_it() {
    let line = r#"{ type: "curves", points: [0, 300, 300, 300, 600, 300, 900, 300], color: "line", ids: ["line"] }"#;
    let rect = r#"{ type: "rects", points: [0, 0, 900, 900], ids: ["rect"] }"#;
    for (layers, taken) in [([rect, line], "line"), ([line, rect], "rect")] {
        let mut window = with_view(&format!(
            r#"return ui.scene({{ layers: [{}, {}], onClick({{ id }}) {{
                if (id === "{taken}") nesso.run("test.fail");
            }} }});"#,
            layers[0], layers[1]
        ));
        window.click_at((420.0, 340.0));
        assert!(window.ui.state.refused.is_some(), "{taken}");
    }
}
