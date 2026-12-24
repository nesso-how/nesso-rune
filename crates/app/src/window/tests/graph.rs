use super::*;
use crate::filter::Filter;

impl Window {
    /// From its row, which counts also the concepts in no project.
    pub fn open_graph(&mut self) {
        let concepts = self.names("concept").len();
        let concepts = nesso_ui::plural!("count.concepts", concepts);
        self.click_on("list-item", &format!("Graph, {concepts}"));
    }

    /// The graph of four concepts, once it is still: three with a relation to "Memory 0".
    fn graph() -> Self {
        let mut window = Self::scene("graph-few");
        window.settle();
        window
    }

    /// It moves at every frame. The rest of the way isn't drawn, which would take seconds.
    fn settle(&mut self) {
        let before = self.ui.state.graph.bounds("Memory 0");
        self.frame();
        assert_ne!(self.ui.state.graph.bounds("Memory 0"), before);
        self.update(|nesso| {
            while nesso.graph.layout.is_moving() {
                nesso.graph.layout.step();
            }
        });
    }

    /// The middle of a bubble, which is over its name.
    fn bubble(&self, name: &str) -> (f32, f32) {
        let other = if name == "Sleep 1" {
            "Habit 2"
        } else {
            "Sleep 1"
        };
        let [[left, _, w, _], [far, _, far_w, _]] =
            [name, other].map(|name| self.ui.state.graph.bounds(name));
        let ((x, y), (far_x, _)) = (self.place(name), self.place(other));
        let scale = (x - far_x) / (left + w / 2.0 - far - far_w / 2.0);
        (x, y - (w / 2.0 + 11.0) * scale)
    }
}

#[test]
fn a_click_selects_a_concept_and_a_double_click_opens_its_project() {
    let mut window = Window::scene("explorer");
    window.open_graph();
    assert_eq!(window.ui.state.explorer.open, None);

    let mut window = Window::graph();
    assert!(!window.shows("causes", &["label"]));
    let hub = window.bubble("Memory 0");
    window.click_at(hub);
    assert_eq!(window.selected(), Some("Memory 0"));
    assert!(window.shows("causes", &["label"]));
    window.press(Key::Escape);
    assert_eq!(window.selected(), None);

    for _ in 0..2 {
        window.click_at(hub);
    }
    // It is also in "Work", which comes later.
    assert_eq!(explorer::title(&window.ui.state), "Learning");
    assert_eq!(window.selected(), Some("Memory 0"));

    // This one is in no project.
    window.open_graph();
    let alone = window.bubble("Working method 3");
    for _ in 0..2 {
        window.click_at(alone);
    }
    assert_eq!(window.ui.state.explorer.open, None);
    assert_eq!(window.selected(), Some("Working method 3"));
}

#[test]
fn a_relation_is_selected_by_its_line() {
    let mut window = Window::graph();
    let (from, to) = (window.bubble("Memory 0"), window.bubble("Sleep 1"));
    window.click_at(((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0));
    assert_eq!(window.ui.state.details.count(), "1 relation");
    assert!(window.shows("is part of", &["label"]));
    // The key does nothing here.
    window.press(Key::Delete);
    assert_eq!(window.ui.state.details.count(), "1 relation");
}

#[test]
fn f_shows_every_concept() {
    let mut window = Window::graph();
    window.press(Key::Text("f".into()));
    window.frame();
    let fitted = window.place("Sleep 1");
    let (x, y) = window.bubble("Memory 0");
    let wheel = rune::WheelEvent::new(0.0, -200.0).at(x, y);
    window.ui.wheel_event(wheel);
    window.frame();
    assert!(!map::near(window.place("Sleep 1"), fitted));
    window.press(Key::Text("f".into()));
    window.frame();
    assert!(map::near(window.place("Sleep 1"), fitted));
}

#[test]
fn the_types_show_only_under_the_pointer() {
    let mut window = Window::graph();
    let (x, y) = window.bubble("Memory 0");
    window.ui.pointer_move(x, y);
    window.frame();
    assert!(window.shows("causes", &["label"]));
    assert_eq!(window.selected(), None);
    window.ui.pointer_move(20.0, 600.0);
    window.frame();
    assert!(!window.shows("causes", &["label"]));
}

#[test]
fn undo_takes_a_concept_out_of_the_graph() {
    let mut window = Window::graph();
    window.run("concept.create", json!({ "name": "Attention" }));
    assert!(window.ui.state.graph.layout.is_moving());
    window.settle();
    window.click_at(window.bubble("Attention"));
    assert_eq!(window.selected(), Some("Attention"));
    window.shortcut('z');
    assert_eq!(window.selected(), None);
    assert!(!window.shows("Attention", &["label"]));
}

#[test]
fn only_what_changes_the_graph_moves_it() {
    let mut window = Window::graph();
    window.click_at(window.bubble("Memory 0"));
    window.click_on("multiline-text-input", "Note");
    window.write("Mine");
    assert!(!window.ui.state.graph.layout.is_moving());

    let before = window.bubble("Habit 2");
    let end = window.hold_at(window.bubble("Memory 0"), (60.0, 0.0));
    assert!(window.ui.state.graph.layout.is_moving());
    window.ui.pointer_up(end.0, end.1);
    window.settle();
    assert_ne!(window.bubble("Habit 2"), before);
}

#[test]
fn it_stays_where_the_person_left_it() {
    let mut window = Window::graph();
    let hub = window.place("Memory 0");
    // The corner is empty.
    window.pull((270.0, 60.0), (1500.0, 60.0));
    let moved = window.place("Memory 0");
    assert!(moved.0 > hub.0 + 1000.0);
    window.click("Learning");
    window.open_graph();
    assert_eq!(window.place("Memory 0"), moved);

    // One found from the search comes into view.
    window.shortcut('k');
    window.write("working");
    window.press(Key::Enter);
    assert_eq!(window.selected(), Some("Working method 3"));
    assert!((260.0..580.0).contains(&window.place("Working method 3").0));
}

#[test]
fn a_row_of_the_panel_includes_a_project_or_hides_it() {
    let mut window = Window::graph();
    let at = window.place("Sleep 1");
    let filter = |window: &Window| window.ui.state.graph.filter.clone();
    window.click("Learning, 1 concept");
    window.click("Work, 2 concepts");
    window.click("Learning, included, 1 concept");
    window.click("1 project included");
    assert_eq!(filter(&window), Filter::default());

    // "Memory 0" is also in "Work".
    window.click("Hide Learning");
    assert!(window.shows("Memory 0", &["label"]));
    window.click("Hide Work");
    assert!(!window.shows("Memory 0", &["label"]));
    assert!(!window.shows("Habit 2", &["label"]));
    window.shortcut('a');
    assert_eq!(window.ui.state.details.selected.len(), 2);
    // Those selected come back while they are.
    let mut hidden = window.ui.state.details.concepts.iter();
    let hidden = hidden.find(|it| it.text("name") == Some("Memory 0"));
    let hidden = hidden.unwrap().id.to_string();
    window.update(|nesso| details::select(nesso, Some(hidden)));
    assert!(window.shows("Memory 0", &["label"]));
    window.press(Key::Escape);
    window.click("Show Work");
    assert!(window.shows("Memory 0", &["label"]));
    window.click("1 project hidden");
    assert_eq!(filter(&window), Filter::default());
    assert!(!window.ui.state.graph.layout.is_moving());
    assert!(map::near(window.place("Sleep 1"), at));
}

#[test]
fn the_pointer_on_a_row_previews_it_until_the_row_goes_away() {
    let mut window = Window::graph();
    let (x, y) = window.find("Work, 2 concepts", BUTTONS);
    window.ui.pointer_move(x, y);
    window.frame();
    assert!(window.ui.state.graph.pointed.is_some());
    window.update(|nesso| {
        nesso.graph.closed.insert(None);
    });
    assert_eq!(window.ui.state.graph.pointed, None);
}

#[test]
fn show_on_graph_replaces_the_filter() {
    let mut window = Window::graph();
    window.click("Hide Learning");
    window.update(|nesso| {
        let project = nesso.graph.places.projects[1].id.to_string();
        details::go(nesso, Some(project.clone()), None);
        nesso.explorer.menu = Some((project, rune::PointerPress { x: 100.0, y: 200.0 }));
    });
    window.click_in_menu("Show on graph");
    assert_eq!(window.ui.state.explorer.open, None);
    assert!(window.shows("Health, included, 1 concept", BUTTONS));
    assert!(window.shows("1 project included", BUTTONS));
}
