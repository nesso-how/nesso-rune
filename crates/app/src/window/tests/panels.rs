use super::*;
use rune::ChromeInsets;

impl Window {
    /// Whether the Explorer and the details are shown.
    pub fn panels(&self) -> [bool; 2] {
        let nesso = &self.ui.state;
        [nesso.sidebar, nesso.details.pane].map(|pane| pane.is_open())
    }
}

#[test]
fn a_panel_is_hidden_and_shown_at_the_same_place() {
    let mut window = Window::scene("concept");
    // As on macOS, and on systems with their buttons at the right.
    let trailing = window.ui.chrome_insets().trailing.max(90.0);
    window
        .ui
        .set_chrome_insets(ChromeInsets::new(70.0, trailing, 40.0));
    window.update(|nesso| nesso.sidebar.set_width(200.0));
    for (panel, inside) in [("the Explorer", "New group"), ("the details", "More")] {
        let [hide, show] = ["Hide", "Show"].map(|act| format!("{act} {panel}"));
        assert!(window.shows(inside, BUTTONS));
        let at = window.find(&hide, BUTTONS);
        assert!((70.0..900.0 - trailing).contains(&at.0));
        window.click(&hide);
        assert!(
            !window.shows(inside, BUTTONS) && !window.shows(&hide, BUTTONS),
            "{panel} at {at:?}: open panels {:?}, {inside:?} at {:?}, {hide:?} at {:?}",
            window.panels(),
            find(&window.ui.accessibility_json(), inside, BUTTONS),
            find(&window.ui.accessibility_json(), &hide, BUTTONS),
        );
        // Once the panel has finished moving.
        window.frame();
        assert_eq!(window.find(&show, BUTTONS), at);
        // Its button has the focus, so the keyboard can undo it.
        window.press(Key::Text(" ".into()));
        assert!(window.shows(inside, BUTTONS));
        window.press(Key::Text(" ".into()));
        assert!(!window.shows(inside, BUTTONS));
    }
    assert_eq!(window.panels(), [false, false]);
}

#[test]
fn hiding_a_panel_keeps_what_is_being_written_there() {
    let mut window = Window::scene("concept");
    window.click_on("text-input", "Name");
    window.write("s");
    window.click("Hide the details");
    assert_eq!(window.selected(), Some("Forgetting curves"));

    window.click("New project");
    window.write("Biology");
    window.click("Hide the Explorer");
    assert!(window.names("project").contains(&"Biology".into()));
}

#[test]
fn a_hidden_panel_comes_back_to_be_written_in() {
    let mut window = Window::scene("hidden-both");
    window.shortcut('l');
    window.write("Spaced");
    window.press(Key::Enter);
    window.write("slows down");
    window.press(Key::Enter);
    let relation = "Forgetting curve > slows down > Spaced repetition";
    assert!(connections::relations(&window).contains(&relation.into()));
    assert_eq!(window.panels(), [false, true]);

    let mut window = Window::scene("first-launch");
    window.click("Hide the Explorer");
    window.click("New project");
    window.write("Biology");
    window.press(Key::Enter);
    assert_eq!(window.names("project"), ["Biology"]);
    assert_eq!(window.panels(), [true, true]);
}

#[test]
fn finding_a_concept_shows_the_details_but_selecting_it_does_not() {
    let mut window = Window::scene("hidden-details");
    window.press(Key::Escape);
    window.click_on("label", "Working memory");
    assert_eq!(window.selected(), Some("Working memory"));
    // Its sections aren't there, so neither are their letters.
    window.press(Key::Text("b".into()));
    assert!(window.records("maps.node", None).is_empty());
    assert_eq!(window.panels(), [true, false]);

    window.shortcut('k');
    window.write("Spaced");
    window.press(Key::Enter);
    assert_eq!(window.selected(), Some("Spaced repetition"));
    assert_eq!(window.panels(), [true, true]);
}
