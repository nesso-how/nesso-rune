//! Several records selected at once.

use super::*;
use rune::PhysicalInput;

impl Window {
    /// Holds Shift, or lets it go.
    pub fn shift(&mut self, shift: bool) {
        let mods = Mods {
            shift,
            ..Mods::default()
        };
        self.ui.physical_input(PhysicalInput::Modifiers(mods));
    }

    pub fn shift_click(&mut self, name: &str) {
        self.shift(true);
        self.click_on("label", name);
        self.shift(false);
    }

    /// What the panel counts.
    pub fn counted(&self) -> String {
        self.ui.state.details.count()
    }

    /// Where these concepts of the map are.
    fn places(&self) -> [(f32, f32); 3] {
        NAMES.map(|name| self.place(name))
    }
}

const NAMES: [&str; 3] = ["Memory", "Attention", "Cognitive load"];

fn all_near(a: [(f32, f32); 3], b: [(f32, f32); 3]) -> bool {
    a.into_iter().zip(b).all(|(a, b)| map::near(a, b))
}

#[test]
fn a_click_with_a_modifier_adds_or_takes_away() {
    let mut window = Window::scene("map");
    window.click_on("label", "Memory");
    for (name, counted) in [
        ("Attention", "2 concepts"),
        ("strengthens", "2 concepts and 1 relation"),
        ("Memory", "1 concept and 1 relation"),
        // It is of three relations: all are added, until all are there.
        ("includes", "1 concept and 4 relations"),
        ("includes", "1 concept and 1 relation"),
        ("Attention", "1 relation"),
        ("strengthens", ""),
        ("Memory", "1 concept"),
        ("Attention", "2 concepts"),
    ] {
        window.shift_click(name);
        assert_eq!(window.counted(), counted, "{name}");
    }
    let empty = window.place("Memory");
    let empty = (empty.0, empty.1 - 60.0);
    window.shift(true);
    window.click_at(empty);
    window.shift(false);
    assert_eq!(window.counted(), "2 concepts");
    window.click_at((empty.0 + 20.0, empty.1));
    assert!(window.ui.state.details.selected.is_empty());

    window.shift_click("Memory");
    window.shift_click("Attention");
    window.click_on("label", "Memory");
    assert_eq!(window.selected(), Some("Memory"));
    assert_eq!(window.counted(), "1 concept");
    window.shift_click("Attention");
    window.press(Key::Escape);
    assert!(window.ui.state.details.selected.is_empty());
}

#[test]
fn a_shared_segment_adds_the_relations_that_are_missing() {
    let mut window = Window::scene("map");
    window.click_at(window.beside("Working memory", -72.0, 0.0));
    assert_eq!(window.counted(), "1 relation");
    window.shift_click("includes");
    assert_eq!(window.counted(), "3 relations");
    window.shift_click("includes");
    assert_eq!(window.counted(), "");
}

#[test]
fn a_rectangle_selects_the_concepts_inside_and_their_relations() {
    let mut window = Window::scene("map");
    let [_, (left, top), (right, bottom)] = window.places();
    let (from, by) = ((left - 60.0, top - 40.0), (right - left + 120.0, 80.0));
    assert_eq!(top, bottom);
    window.shift(true);
    let end = window.hold_at(from, by);
    // Only what is whole inside counts, once it is done.
    window.press(Key::Escape);
    window.release(end);
    assert_eq!(window.counted(), "1 relation");
    let end = window.hold_at(from, by);
    window.release(end);
    assert_eq!(window.counted(), "2 concepts and 2 relations");
    let end = window.hold_at(from, (by.0 - 60.0, by.1));
    window.release(end);
    assert_eq!(window.counted(), "1 concept");
}

#[test]
fn everything_in_view_is_selected_at_once() {
    let mut window = Window::scene("map");
    window.shortcut('a');
    assert_eq!(window.counted(), "8 concepts and 9 relations");
    window.click_on("list-item", "Graph");
    assert_eq!(window.counted(), "");
    window.shortcut('a');
    assert_eq!(window.counted(), "8 concepts and 9 relations");
    window.press(Key::Delete);
    assert_eq!(window.names("concept").len(), 8);
}

#[test]
fn a_drag_moves_all_the_selected_concepts_in_one_step() {
    let mut window = Window::scene("map");
    let before = window.places();
    window.click_on("label", "Memory");
    window.shift_click("Attention");
    let by = |[a, b, c]: [(f32, f32); 3], x: f32| [(a.0 + x, a.1), (b.0 + x, b.1), c];

    let end = window.hold("Memory", (-50.0, 0.0));
    assert!(all_near(window.places(), by(before, -50.0)));
    window.press(Key::Escape);
    window.release(end);
    assert!(all_near(window.places(), before));

    let end = window.hold("Attention", (-50.0, 0.0));
    window.release(end);
    let after = window.places();
    assert!(all_near(after, by(before, -50.0)));
    assert_eq!(window.counted(), "2 concepts");
    undo(&mut window);
    assert!(all_near(window.places(), before));
    window.run("history.redo", json!({}));
    assert!(all_near(window.places(), after));

    // One that isn't selected moves alone.
    let (x, y) = after[2];
    let end = window.hold("Cognitive load", (0.0, 40.0));
    window.release(end);
    assert!(all_near(
        window.places(),
        [after[0], after[1], (x, y + 40.0)]
    ));
}

#[test]
fn delete_takes_away_all_the_selected_in_one_step() {
    let mut window = Window::scene("map-both");
    let count = |window: &Window| (window.count("concept"), window.count("relation"));
    let before = count(&window);
    assert_eq!(before, (8, 9));
    window.press(Key::Delete);
    // Two of the four are also in another project, with the relation between them.
    assert_eq!(count(&window), (6, 1));
    assert_eq!(window.ui.state.details.concepts.len(), 4);
    assert_eq!(window.counted(), "");
    undo(&mut window);
    assert_eq!(count(&window), before);
    assert_eq!(window.ui.state.details.concepts.len(), 8);
}

#[test]
fn deleting_all_the_concepts_of_a_project_can_delete_it_too() {
    // Alone in its project, it would be deleted without asking if it weren't the last.
    let mut window = Window::scene("project-empty");
    window.click("New concept");
    window.write("Cell");
    window.press(Key::Enter);
    let projects = window.names("project").len();
    window.click("More");
    window.click_in_menu("Delete concept");
    window.click("Also delete the project that is left empty");
    window.click("Delete");
    assert!(!window.names("concept").contains(&"Cell".into()));
    assert_eq!(window.names("project").len(), projects - 1);

    for (also, left, says) in [
        (false, 2, "No concepts yet"),
        (true, 0, "What are you studying?"),
    ] {
        let mut window = Window::scene("delete-all");
        if also {
            window.click("Also delete the 2 projects that are left empty");
        }
        window.click("Delete");
        assert_eq!(window.names("concept").len(), 0);
        assert_eq!(window.names("project").len(), left);
        window.update(|nesso| details::go(nesso, None, None));
        window.frame();
        assert!(window.shows(says, &["label"]), "{says}");
        undo(&mut window);
        assert_eq!(window.names("concept").len(), 8);
        assert_eq!(window.names("project").len(), 2);
    }
}

#[test]
fn the_menu_removes_or_deletes_several_and_asks_only_for_those_shared() {
    let mut window = Window::scene("map-concepts");
    window.click("More");
    assert!(!window.shows("Connect to…", &["menu-item"]));
    window.click_in_menu("Remove from project");
    assert_eq!(window.names("concept").len(), 8);
    assert_eq!(window.ui.state.details.concepts.len(), 4);
    undo(&mut window);
    assert_eq!(window.ui.state.details.concepts.len(), 8);

    window.click_on("label", "Attention");
    window.shift_click("Exercise");
    window.click("More");
    window.click_in_menu("Delete 2 concepts");
    assert_eq!(window.names("concept").len(), 6);
    undo(&mut window);

    window.click_on("label", "Attention");
    window.shift_click("Memory");
    window.click("More");
    window.click_in_menu("Delete 2 concepts");
    assert_eq!(window.names("concept").len(), 8);
    window.click("Delete");
    assert_eq!(window.names("concept").len(), 6);
    undo(&mut window);
    assert_eq!(window.names("concept").len(), 8);
}

#[test]
fn a_project_opened_from_the_panel_keeps_the_selected_it_has() {
    let mut window = Window::scene("map-concepts");
    assert!(window.shows("Memory, 4 of 4", &["list-item"]));
    window.click_on("list-item", "Better sleep and memory, 2 of 4");
    assert_eq!(window.counted(), "2 concepts");
    window.click_on("list-item", "Sleep");
    assert_eq!(window.selected(), Some("Sleep"));
    assert_eq!(window.counted(), "1 concept");
}

#[test]
fn relations_of_one_type_are_renamed_and_inverted_together() {
    let mut window = Window::scene("map-relations");
    let includes = |window: &Window, kind: &str| {
        let relations = connections::relations(window);
        let from = format!("Memory > {kind} > ");
        let to = format!(" > {kind} > Memory");
        let count =
            |found: &dyn Fn(&String) -> bool| relations.iter().filter(|it| found(it)).count();
        (
            count(&|it| it.starts_with(&from)),
            count(&|it| it.ends_with(&to)),
        )
    };
    window.click("Invert");
    assert_eq!(includes(&window, "includes"), (0, 3));
    window.click_on("text-input", "Type");
    window.shortcut('a');
    window.write("is");
    window.press(Key::Enter);
    assert_eq!(includes(&window, "is"), (0, 3));
    undo(&mut window);
    assert_eq!(includes(&window, "includes"), (0, 3));
    undo(&mut window);
    assert_eq!(includes(&window, "includes"), (3, 0));

    // If one can't be inverted, none is.
    let [source, target] = ["Semantic memory", "Memory"].map(|name| window.concept(name));
    let twin = json!({ "source": source, "target": target, "type": "includes" });
    window.run("relation.create", twin);
    window.click("Invert");
    assert!(window.ui.state.refused.is_some());
    assert_eq!(includes(&window, "includes"), (3, 1));
    undo(&mut window);
    assert_eq!(includes(&window, "includes"), (3, 0));

    // Those of different types only have their count.
    window.shift_click("strengthens");
    assert_eq!(window.counted(), "4 relations");
    assert!(!window.shows("Type", &["text-input"]));
    assert!(!window.shows("Invert", BUTTONS));
}
