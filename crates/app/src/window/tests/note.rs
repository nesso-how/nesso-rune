use super::*;

const NOTE: &str = "scroll/input";

fn note() -> Window {
    let mut window = Window::scene("project-empty");
    window.click_on("multiline-text-input", "Note");
    window
}

#[test]
fn formatted_text_is_composed_and_undone_as_any_other() {
    let mut window = note();
    window.write("- a **caf");
    window.compose("´");
    window.ui.ime(rune::Ime::Commit("é".into()));
    window.write("** *b*");
    window.press(Key::Enter);
    window.write("c");
    assert!(notes(&window).contains(&"- a **café** *b*\n- c".into()));
    // The cursor steps over what is hidden, and takes nothing of it away.
    for _ in 0..5 {
        window.press(Key::Left);
    }
    window.write("!");
    assert!(notes(&window).contains(&"- a **café** *b!*\n- c".into()));
    for _ in 0..12 {
        window.shortcut('z');
    }
    assert_eq!(notes(&window).len(), 2);
}

#[test]
fn the_cursor_stays_in_view_in_a_long_note() {
    let mut window = note();
    let in_view = |window: &Window| {
        let [_, y, _, height] = window.ui.input_caret(NOTE).unwrap();
        // The note starts at 172, and leaves 8 points above and below its text.
        assert!(y >= 172.0 && y + height <= 477.0, "{y} {height}");
    };
    for line in 0..30 {
        // A heading is taller, but only once the space after its `#` is written.
        for letter in ["# One\n", "- two\n", "> three\n", "four\n"][line % 4].chars() {
            match letter {
                '\n' => window.press(Key::Enter),
                letter => window.press(Key::Text(letter.into())),
            }
            in_view(&window);
        }
    }
    for _ in 0..30 {
        window.press(Key::Up);
        in_view(&window);
    }
}

#[test]
fn a_link_opens_only_with_the_command_key() {
    let mut window = note();
    window.write("[water](https://nesso.how)");
    window.press(Key::Tab);
    let [x, y, _, height] = window.ui.text_line(NOTE, 0).unwrap().rect;
    let water = (x + 8.0, y + height / 2.0);
    window.click_at(water);
    assert!(window.ui.take_url_requests().is_empty());
    window.press(Key::Tab);
    window
        .ui
        .physical_input(rune::PhysicalInput::Modifiers(command()));
    window.click_at(water);
    assert_eq!(window.ui.take_url_requests(), ["https://nesso.how"]);
}

#[test]
fn a_list_is_written_with_return_and_tab() {
    let mut window = note();
    window.write("- a");
    window.press(Key::Enter);
    window.press(Key::Tab);
    window.write("b");
    assert!(notes(&window).contains(&"- a\n  - b".into()));
    for _ in 0..3 {
        window.press(Key::Enter);
    }
    window.write("c");
    assert!(notes(&window).contains(&"- a\n  - b\nc".into()));
    // Outside a list Tab leaves the note.
    window.press(Key::Tab);
    window.write("d");
    assert!(notes(&window).contains(&"- a\n  - b\nc".into()));
}

#[test]
fn shortcuts_and_the_menu_format() {
    let mut window = note();
    window.write("a");
    window.shortcut('a');
    window.shortcut('b');
    assert!(notes(&window).contains(&"**a**".into()));
    window.press(Key::ContextMenu);
    window.ui.resolve_popup(Some("Italic")).unwrap();
    window.frame();
    assert!(notes(&window).contains(&"***a***".into()));
    // What Shift and 8 type on an Italian keyboard.
    let mods = Mods {
        shift: true,
        ..command()
    };
    let key = Key::Command('(');
    let bullets = rune::PhysicalKeyCode::Digit8;
    window.ui.key_with(KeyEvent { key, mods }, bullets, None);
    window.frame();
    assert!(notes(&window).contains(&"- ***a***".into()));
    window.shortcut('z');
    assert!(notes(&window).contains(&"***a***".into()));
}

#[test]
fn a_box_is_ticked_with_a_click_and_undone_alone() {
    let mut window = note();
    window.write("- [ ] a");
    // Return ends the list, and the box shows as one.
    window.press(Key::Enter);
    window.press(Key::Enter);
    window.write("b");
    let [x, y, _, height] = window.ui.text_line(NOTE, 0).unwrap().rect;
    window.click_at((x + 5.0, y + height / 2.0));
    window.write("c");
    assert!(notes(&window).contains(&"- [x] a\nbc".into()));
    window.press(Key::Tab);
    window.click_at((x + 5.0, y + height / 2.0));
    assert!(notes(&window).contains(&"- [ ] a\nbc".into()));
    window.shortcut('z');
    assert!(notes(&window).contains(&"- [x] a\nbc".into()));
}

#[test]
fn an_address_is_pasted_as_a_link() {
    let mut window = note();
    let board = rune::clipboard::memory();
    window.ui.use_clipboard(&board);
    window.write("water");
    window.shortcut('a');
    board.set_content(rune::ClipboardContent::new("https://nesso.how"));
    window.shortcut('v');
    window.shortcut('v');
    let expected = "[water](https://nesso.how)https://nesso.how";
    assert!(notes(&window).contains(&expected.into()));
}

#[test]
fn a_pause_separates_what_is_undone() {
    let mut window = note();
    window.write("a");
    window.write("b");
    window.ui.frame(2.0);
    window.write("c");
    window.shortcut('z');
    assert!(notes(&window).contains(&"ab".into()));
    window.shortcut('z');
    assert_eq!(notes(&window).len(), 2);
}

#[test]
fn checking_a_note_keeps_the_edit_and_undo_brings_back_the_strip() {
    let mut window = Window::scene("note-strip");
    let concept = window.ui.state.details.concept().unwrap().id.clone();
    let record = |window: &Window| {
        window
            .ui
            .state
            .document()
            .unwrap()
            .get(&concept)
            .unwrap()
            .clone()
    };
    let originals = record(&window).originals.clone();
    assert_eq!(originals.len(), 2);
    window.click_on("multiline-text-input", "Note");
    window.write("A reminder: ");
    assert!(window.shows("Done", BUTTONS));
    let written = record(&window);
    assert_eq!(written.originals, originals);

    window.click("Done");
    let accepted = record(&window);
    assert!(accepted.originals.is_empty());
    assert_eq!(accepted.text("note"), written.text("note"));
    assert!(!window.shows("Done", BUTTONS));

    window.click("Undo");
    assert!(window.shows("Done", BUTTONS));
    assert_eq!(record(&window), written);
}
