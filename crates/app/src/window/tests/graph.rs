use super::*;

impl Window {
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

    fn shows(&self, text: &str) -> bool {
        find(&self.ui.accessibility_json(), text, &["label"]).is_some()
    }
}

#[test]
fn a_click_selects_a_concept_and_a_double_click_opens_its_project() {
    let mut window = Window::scene("explorer");
    window.click_on("list-item", "Graph");
    assert_eq!(window.ui.state.explorer.open, None);

    let mut window = Window::graph();
    assert!(!window.shows("causes"));
    let hub = window.bubble("Memory 0");
    window.click_at(hub);
    assert_eq!(window.selected(), Some("Memory 0"));
    assert!(window.shows("causes"));
    window.press(Key::Escape);
    assert_eq!(window.selected(), None);

    for _ in 0..2 {
        window.click_at(hub);
    }
    // It is also in "Work", which comes later.
    assert_eq!(explorer::title(&window.ui.state), "Learning");
    assert_eq!(window.selected(), Some("Memory 0"));

    // This one is in no project.
    window.click_on("list-item", "Graph");
    let alone = window.bubble("Working method 3");
    for _ in 0..2 {
        window.click_at(alone);
    }
    assert_eq!(window.ui.state.explorer.open, None);
    assert_eq!(window.selected(), Some("Working method 3"));
}

#[test]
fn the_types_show_only_under_the_pointer() {
    let mut window = Window::graph();
    let (x, y) = window.bubble("Memory 0");
    window.ui.pointer_move(x, y);
    window.frame();
    assert!(window.shows("causes"));
    assert_eq!(window.selected(), None);
    window.ui.pointer_move(20.0, 600.0);
    window.frame();
    assert!(!window.shows("causes"));
}

#[test]
fn undo_takes_a_concept_out_of_the_graph() {
    let mut window = Window::graph();
    window.update(|nesso| {
        nesso.run("concept.create", json!({ "name": "Attention" }));
    });
    assert!(window.ui.state.graph.layout.is_moving());
    window.settle();
    window.click_at(window.bubble("Attention"));
    assert_eq!(window.selected(), Some("Attention"));
    window.shortcut('z');
    assert_eq!(window.selected(), None);
    assert!(!window.shows("Attention"));
}

#[test]
fn only_what_changes_the_graph_moves_it() {
    let mut window = Window::graph();
    window.click_at(window.bubble("Memory 0"));
    window.click_on("multiline-text-input", "Note");
    window.write("Mine");
    assert!(!window.ui.state.graph.layout.is_moving());

    let before = window.bubble("Habit 2");
    let (x, y) = window.bubble("Memory 0");
    window.ui.pointer_move(x, y);
    window.ui.pointer_down(x, y);
    window.ui.pointer_move(x + 60.0, y);
    window.frame();
    assert!(window.ui.state.graph.layout.is_moving());
    window.ui.pointer_up(x + 60.0, y);
    window.settle();
    assert_ne!(window.bubble("Habit 2"), before);
}

#[test]
fn it_stays_where_the_person_left_it() {
    let mut window = Window::graph();
    let hub = window.place("Memory 0");
    // The corner is empty.
    window.ui.pointer_move(270.0, 60.0);
    window.ui.pointer_down(270.0, 60.0);
    window.ui.pointer_move(1500.0, 60.0);
    window.ui.pointer_up(1500.0, 60.0);
    window.frame();
    let moved = window.place("Memory 0");
    assert!(moved.0 > hub.0 + 1000.0);
    window.click("Learning");
    window.click_on("list-item", "Graph");
    assert_eq!(window.place("Memory 0"), moved);

    // One found from the search comes into view.
    window.shortcut('k');
    window.write("working");
    window.press(Key::Enter);
    assert_eq!(window.selected(), Some("Working method 3"));
    assert!((260.0..580.0).contains(&window.place("Working method 3").0));
}
