//! Copying concepts and pasting them in another project.

use super::map::ELSEWHERE;
use super::*;
use rune::ClipboardContent;

/// Another project of the scene "map-concepts", with two of its concepts.
const OTHER: &str = "Better sleep and memory";

impl Window {
    /// What a copy writes on the system's clipboard.
    fn copied(&mut self) -> Option<String> {
        let copy = self.ui.take_copy_request();
        copy.map(|copy| copy.content().text().to_owned())
    }

    fn copy(&mut self) -> String {
        self.shortcut('c');
        self.copied().expect("something is copied")
    }

    /// Presses Cmd+V, and returns the request to read the clipboard, if there is one.
    fn ask_to_paste(&mut self) -> Option<u64> {
        self.shortcut('v');
        self.ui.take_clipboard_read_requests().pop().map(|it| it.id)
    }

    fn answer(&mut self, request: u64, text: &str) {
        let content = ClipboardContent::new(text);
        assert!(self.ui.complete_clipboard_read(request, content));
        self.frame();
    }

    fn paste(&mut self, text: &str) {
        let request = self.ask_to_paste().expect("the clipboard is read");
        self.answer(request, text);
    }

    fn here(&self) -> usize {
        self.ui.state.details.concepts.len()
    }

    fn open_new_project(&mut self) {
        self.update(|nesso| {
            let project = nesso.run("project.create", json!({ "name": "New" }));
            let id = project.unwrap()["id"].as_str().unwrap().to_owned();
            details::go(nesso, Some(id), None);
        });
    }
}

#[test]
fn pasted_concepts_are_the_same_ones_in_one_step() {
    let mut window = Window::scene("map-concepts");
    let concepts = window.names("concept");
    let text = window.copy();
    assert_eq!(text, "Attention\nExercise\nMemory\nSleep");
    window.click(OTHER);
    assert_eq!(window.here(), 2);
    // Some systems change the ends of lines.
    window.paste(&(text.replace('\n', "\r\n") + "\r\n"));
    assert_eq!(window.here(), 4);
    assert_eq!(window.counted(), "4 concepts");
    assert_eq!(window.names("concept"), concepts);
    undo(&mut window);
    assert_eq!(window.here(), 2);
    window.run("history.redo", json!({}));

    // Again, they are only selected, and there is nothing more to undo.
    window.press(Key::Escape);
    window.paste(&text);
    assert_eq!(window.counted(), "4 concepts");
    undo(&mut window);
    assert_eq!(window.here(), 2);
}

#[test]
fn copying_a_relation_takes_the_concepts_at_its_ends() {
    let mut window = Window::scene("map");
    assert_eq!(window.counted(), "1 relation");
    window.click("More");
    window.click_in_menu("Copy");
    let text = window.copied().expect("something is copied");
    assert_eq!(text, "Memory\nSleep");
    // Copying nothing keeps it.
    window.press(Key::Escape);
    window.shortcut('c');
    assert_eq!(window.copied(), None);
    window.open_new_project();
    window.paste(&text);
    assert_eq!(window.counted(), "2 concepts");
    assert!(window.shows("strengthens", &["label"]));
}

#[test]
fn concepts_are_copied_from_the_graph_but_not_pasted_there() {
    let mut window = Window::scene("graph-concepts");
    let text = window.copy();
    assert_eq!(window.ask_to_paste(), None);
    window.open_new_project();
    window.paste(&text);
    assert_eq!(window.here(), text.lines().count());
}

#[test]
fn concepts_deleted_in_the_meantime_are_skipped() {
    let mut window = Window::scene("map-concepts");
    let text = window.copy();
    window.open_new_project();
    let delete = |window: &mut Window, name| {
        let id = window.concept(name);
        window.run("concept.delete", json!({ "id": id }));
    };
    delete(&mut window, "Sleep");
    let request = window.ask_to_paste().unwrap();
    delete(&mut window, "Memory");
    window.answer(request, &text);
    assert_eq!(window.counted(), "2 concepts");
    assert_eq!(window.ui.state.refused, None);

    delete(&mut window, "Attention");
    delete(&mut window, "Exercise");
    window.paste(&text);
    assert_eq!(window.here(), 0);
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn nothing_is_pasted_if_the_clipboard_has_something_else() {
    let mut window = Window::scene("map-concepts");
    window.copy();
    window.open_new_project();
    window.paste("Attention");
    assert_eq!(window.here(), 0);
    assert_eq!(window.ui.state.refused, None);
    window.paste("");
    assert_eq!(window.here(), 0);
    assert!(window.ui.state.refused.is_some());
}

#[test]
fn a_late_answer_pastes_nothing_elsewhere() {
    let mut window = Window::scene("map-concepts");
    let text = window.copy();
    window.open_new_project();
    let request = window.ask_to_paste().unwrap();
    window.click(OTHER);
    window.answer(request, &text);
    assert_eq!(window.here(), 2);
    // A question is about what is selected.
    let request = window.ask_to_paste().unwrap();
    window.update(|nesso| nesso.question = Some(messages::Question::DeleteSelected(1)));
    window.answer(request, &text);
    assert_eq!(window.here(), 2);
}

#[test]
fn fields_dialogs_and_menus_keep_their_own_keys() {
    for (name, focus) in ELSEWHERE {
        let mut window = Window::scene("concept");
        window.copy();
        focus(&mut window);
        window.shortcut('c');
        assert_eq!(window.copied(), None, "{name}");
        assert_eq!(window.ask_to_paste(), None, "{name}");
    }
    let mut window = Window::scene("concept");
    window.copy();
    window.click_on("text-input", "Name");
    window.shortcut('a');
    window.shortcut('c');
    assert_eq!(window.copied().as_deref(), Some("Forgetting curve"));
    assert_eq!(window.ask_to_paste(), None);
    let request = window.ui.take_paste_requests().pop().unwrap();
    let content = ClipboardContent::new("Pasted");
    window.ui.complete_paste(request.id, Some(content));
    window.frame();
    window.press(Key::Enter);
    assert_eq!(window.selected(), Some("Pasted"));
}

#[test]
fn unrelated_concepts_pasted_together_dont_overlap() {
    let mut window = Window::scene("map");
    let memory = window.ui.state.explorer.open.clone();
    window.update(|nesso| {
        details::go(nesso, None, None);
        let long = "A name much longer than all of the others";
        let ids = ["Stress", long, "Sugar", "Light", "Water"].map(|name| {
            let created = nesso.run("concept.create", json!({ "name": name }));
            created.unwrap()["id"].as_str().unwrap().to_owned()
        });
        details::select(nesso, ids);
    });
    let text = window.copy();
    window.update(|nesso| details::go(nesso, memory, None));
    window.paste(&text);
    assert_eq!(window.here(), 13);

    let tree = window.ui.accessibility_json();
    let mut boxes: Vec<(String, [f32; 4])> = Vec::new();
    for name in window.names("concept") {
        let [x, y, w, h] = bounds(&tree, &name, &["label"]).expect("it is on the map");
        for (other, [left, top, width, height]) in &boxes {
            let apart = x + w <= *left || left + width <= x || y + h <= *top || top + height <= y;
            assert!(apart, "{name} is on {other}");
        }
        boxes.push((name, [x, y, w, h]));
    }
}
