//! Writing the name of a concept over it, on the map.

use super::{map::with_view, *};
use rune::WheelEvent;

const NAME: &str = "Working memory";
/// On the empty space of the map.
const EMPTY: (f32, f32) = (420.0, 200.0);

impl Window {
    fn double_click(&mut self, at: (f32, f32)) {
        self.click_at(at);
        self.click_at(at);
    }

    /// With the right panel hidden, so that its name can't be taken for this one.
    fn renaming() -> Self {
        let mut window = Self::scene("hidden-details");
        window.double_click(window.place(NAME));
        assert!(window.field().is_some());
        window
    }

    /// Where the field over a concept is, if there is one.
    fn field(&self) -> Option<[f32; 4]> {
        assert!(!self.panels()[1]);
        bounds(&self.ui.accessibility_json(), "Name", &["text-input"])
    }

    fn has(&self, concept: &str) -> bool {
        self.names("concept").contains(&concept.into())
    }
}

#[test]
fn a_name_is_written_over_its_concept() {
    type Open = fn(&mut Window);
    let opens: [(&str, Open); 2] = [
        ("a double click", |w| w.double_click(w.place(NAME))),
        ("Enter", |w| {
            w.click_at(w.place(NAME));
            w.press(Key::Enter);
        }),
    ];
    for (open, how) in opens {
        for (end, name) in [(Key::Enter, "Sleep"), (Key::Escape, NAME)] {
            let mut window = Window::scene("hidden-details");
            let ((x, y), places) = (window.place(NAME), window.count("membership"));
            how(&mut window);
            let [left, top, width, height] = window.field().expect(open);
            assert!((left..left + width).contains(&x) && (top..top + height).contains(&y));
            // It was all selected.
            window.write("Sleep");
            assert!(window.has(NAME), "{open}");
            window.press(end);
            assert_eq!(window.selected(), Some(name), "{open}");
            assert_eq!(window.field(), None);
            undo(&mut window);
            // Giving up isn't a step. That before is of the sample, which adds a concept to a project.
            assert!(window.has(NAME));
            assert_eq!(window.count("membership") == places, name == "Sleep");
        }
    }
}

#[test]
fn a_name_on_the_map_is_saved_whatever_comes_next() {
    type Next = fn(&mut Window);
    let cases: [(&str, Next); 7] = [
        ("the empty space", |w| w.click_at(EMPTY)),
        ("another concept", |w| {
            w.click_at(w.place("Forgetting curve"))
        }),
        ("another name", |w| {
            w.double_click(w.place("Forgetting curve"));
        }),
        ("a new concept", |w| w.click("New concept")),
        ("another project", |w| w.click("Reading list")),
        ("a command", |w| {
            w.run("project.create", json!({ "name": "Biology" }));
        }),
        ("the search", |w| w.shortcut('k')),
    ];
    for (what, next) in cases {
        let mut window = Window::renaming();
        window.write("Caf");
        window.compose("é");
        next(&mut window);
        window.frame();
        assert!(window.has("Café"), "{what}");
    }
}

#[test]
fn another_window_saves_a_name_on_the_map_and_keeps_its_field() {
    let mut window = Window::renaming();
    window.write("Slee");
    window.ui.window_focus(false);
    window.frame();
    assert!(window.has("Slee"));
    window.ui.window_focus(true);
    window.frame();
    assert!(window.field().is_some());
    window.write("p");
    window.press(Key::Enter);
    assert_eq!(window.selected(), Some("Sleep"));
    assert_eq!(window.field(), None);
    undo(&mut window);
    assert!(window.has(NAME));
}

#[test]
fn a_name_on_the_map_is_saved_before_closing() {
    let folder = Folder::new("renaming");
    let mut window = Window::new();
    window.ui.state.open(Ok(folder.0.clone()), &Json::Null);
    window.wait_open();
    window.click("New project");
    window.press(Key::Enter);
    window.click("New concept");
    window.write("Slee");
    window.compose("p");
    window.quit();
    let storage = folder.open().unwrap();
    let concepts = storage.document().list("concept", &Fields::new());
    assert_eq!(concepts.unwrap()[0].text("name"), Some("Sleep"));
}

#[test]
fn an_empty_or_equal_name_on_the_map_changes_nothing() {
    for name in ["", " ", NAME, "Working memory "] {
        let mut window = Window::renaming();
        let places = window.count("membership");
        window.press(Key::Backspace);
        window.write(name);
        window.press(Key::Enter);
        assert_eq!(window.selected(), Some(NAME));
        undo(&mut window);
        // The last step of the sample.
        assert_eq!(window.count("membership"), places - 1, "{name:?}");
    }
}

#[test]
fn what_is_written_in_a_name_never_reaches_the_map() {
    let mut window = Window::renaming();
    let boxes = window.shows("Boxes around nearby concepts", BUTTONS);
    window.write("fgb");
    window.press(Key::Backspace);
    window.press(Key::Delete);
    window.shortcut('a');
    window.press(Key::Delete);
    window.write("bg f");
    // The field's own undo, not that of the document.
    window.shortcut('z');
    window.write("G");
    let names = window.names("concept");
    assert!(names.len() == 3 && names.contains(&NAME.into()));
    window.press(Key::Enter);
    assert!(window.selected().unwrap().ends_with('G'));
    assert!(boxes && window.records("maps.node", None).is_empty());
    assert_eq!(window.ui.state.details.concepts.len(), 3);
}

#[test]
fn a_new_concept_is_named_on_the_map_without_the_panel() {
    let mut window = Window::scene("hidden-details");
    window.click("New concept");
    assert!(window.field().is_some());
    window.write("Sleep");
    window.press(Key::Enter);
    assert_eq!(window.selected(), Some("Sleep"));

    window.press(Key::Escape);
    window.double_click(EMPTY);
    window.write("Rest");
    window.press(Key::Enter);
    let at = window.place("Rest");
    assert!((at.0 - EMPTY.0).abs() < 1.0 && (at.1 - EMPTY.1).abs() < 1.0);
    assert!(!window.panels()[1]);
}

#[test]
fn a_concept_that_goes_away_takes_its_field_with_it() {
    let undone: fn(&mut Window) = |w| {
        undo(w);
        undo(w);
    };
    let deleted: fn(&mut Window) = |w| {
        let id = w.ui.state.details.selected[0].clone();
        w.update(move |nesso| drop(nesso.run("concept.delete", json!({ "id": id }))));
    };
    for go in [undone, deleted] {
        let mut window = Window::scene("hidden-details");
        window.click("New concept");
        window.write("Sleep");
        go(&mut window);
        assert_eq!(window.field(), None);
        assert!(!window.has("Sleep") && window.selected().is_none());
        assert_eq!(window.ui.state.refused, None);
        // The keys are the map's again.
        window.press(Key::Text("f".into()));
        window.click_at(window.place(NAME));
        window.press(Key::Enter);
        assert!(window.field().is_some());
    }
}

#[test]
fn the_field_follows_the_map_and_stays_readable() {
    let mut window = Window::renaming();
    let middle = |[x, y, w, h]: [f32; 4]| (x + w / 2.0, y + h / 2.0);
    let before = window.field().unwrap();
    let (x, y) = middle(before);
    window.write("Sleep");
    // Also with the pointer on the field.
    for (wheel, larger) in [(400.0, true), (-1200.0, false)] {
        window.ui.wheel_event(WheelEvent::new(0.0, wheel).at(x, y));
        window.frame();
        let field = window.field().unwrap();
        assert_eq!(field[3] > before[3] + 1.0, larger);
        // Never smaller than at 100%.
        assert!(field[3] > 15.0, "{field:?}");
        let concept = window.place(NAME);
        let field = middle(field);
        assert!((field.0 - concept.0).abs() < 4.0 && (field.1 - concept.1).abs() < 4.0);
    }
    window.press(Key::Enter);
    assert!(window.has("Sleep"));
}

#[test]
fn the_field_grows_with_the_name_and_stays_in_view() {
    let mut window = Window::renaming();
    let before = window.field().unwrap()[2];
    window.write(&"long name ".repeat(3));
    let after = window.field().unwrap()[2];
    assert!(after > before + 20.0);
    window.write(&"long name ".repeat(12));
    let [left, _, width, _] = window.field().unwrap();
    assert!(left > 260.0 && left + width < 900.0 && width > after);
}

#[test]
fn a_name_that_cannot_be_saved_stays_over_its_concept() {
    let mut window = Window::renaming();
    window.write("Sleep");
    window.update(|nesso| {
        let open = mem::replace(&mut nesso.phase, Phase::Closing);
        details::select(nesso, None);
        nesso.phase = open;
    });
    window.frame();
    assert!(window.ui.state.refused.is_some() && window.has(NAME));
    assert!(window.field().is_some());
    window.click_at(EMPTY);
    assert!(window.has("Sleep") && window.selected().is_none());
}

#[test]
fn where_the_concept_is_not_drawn_its_name_is_in_the_panel() {
    // On the graph.
    let mut window = Window::scene("graph-few");
    window.update(|nesso| {
        nesso.details.pane.set_open(false);
        let concept = nesso.details.concepts[0].id.to_string();
        details::select(nesso, [concept]);
    });
    window.press(Key::Enter);
    assert!(window.panels()[1]);
    window.write("Rest");
    window.press(Key::Enter);
    assert_eq!(window.selected(), Some("Rest"));

    // In a view that asks for one it doesn't show, or shows only with others.
    for ids in ["", "ids: [[selection[0], \"b\"]]", "ids: [\"b\"]"] {
        let mut window = with_view(&format!(
            r#"const {{ selection }} = arguments[1];
            const layer = {{ type: "rects", points: [0, 0, 900, 900], color: "sand", {ids} }};
            return ui.scene({{
                layers: [layer],
                onClick() {{ nesso.select(selection, {{ rename: true }}); }},
            }});"#
        ));
        window.update(|nesso| nesso.details.pane.set_open(false));
        window.click_at(EMPTY);
        assert!(window.panels()[1], "{ids}");
        window.write("Sleep");
        window.press(Key::Enter);
        assert_eq!(window.selected(), Some("Sleep"), "{ids}");
    }
}

#[test]
fn only_one_concept_is_renamed() {
    let mut window = Window::scene("hidden-details");
    window.shortcut('a');
    window.press(Key::Enter);
    window.press(Key::Escape);
    window.press(Key::Enter);
    assert!(!window.panels()[1]);
    assert_eq!(window.field(), None);
}
