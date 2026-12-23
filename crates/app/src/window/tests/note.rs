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
    window.press(Key::Enter, Mods::default());
    window.write("c");
    assert!(notes(&window).contains(&"- a **café** *b*\n- c".into()));
    // The cursor steps over what is hidden, and takes nothing of it away.
    for _ in 0..5 {
        window.press(Key::Left, Mods::default());
    }
    window.write("!");
    assert!(notes(&window).contains(&"- a **café** *b!*\n- c".into()));
    for _ in 0..12 {
        window.press(Key::Command('z'), command());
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
                '\n' => window.press(Key::Enter, Mods::default()),
                letter => window.press(Key::Text(letter.into()), Mods::default()),
            }
            in_view(&window);
        }
    }
    for _ in 0..30 {
        window.press(Key::Up, Mods::default());
        in_view(&window);
    }
}

#[test]
fn a_link_opens_only_with_the_command_key() {
    let mut window = note();
    window.write("[water](https://nesso.how)");
    window.press(Key::Tab, Mods::default());
    let [x, y, _, height] = window.ui.text_line(NOTE, 0).unwrap().rect;
    let water = (x + 8.0, y + height / 2.0);
    window.click_at(water);
    assert!(window.ui.take_url_requests().is_empty());
    window.press(Key::Tab, Mods::default());
    window
        .ui
        .physical_input(rune::PhysicalInput::Modifiers(command()));
    window.click_at(water);
    assert_eq!(window.ui.take_url_requests(), ["https://nesso.how"]);
}

#[test]
fn a_list_is_written_with_return_and_tab() {
    let mut window = note();
    let press = |window: &mut Window, key| window.press(key, Mods::default());
    window.write("- a");
    press(&mut window, Key::Enter);
    press(&mut window, Key::Tab);
    window.write("b");
    assert!(notes(&window).contains(&"- a\n  - b".into()));
    for _ in 0..3 {
        press(&mut window, Key::Enter);
    }
    window.write("c");
    assert!(notes(&window).contains(&"- a\n  - b\nc".into()));
    // Outside a list Tab leaves the note.
    press(&mut window, Key::Tab);
    window.write("d");
    assert!(notes(&window).contains(&"- a\n  - b\nc".into()));
}

#[test]
fn shortcuts_and_the_menu_format() {
    let mut window = note();
    window.write("a");
    window.press(Key::Command('a'), command());
    window.press(Key::Command('b'), command());
    assert!(notes(&window).contains(&"**a**".into()));
    window.press(Key::ContextMenu, Mods::default());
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
    window.press(Key::Command('z'), command());
    assert!(notes(&window).contains(&"***a***".into()));
}

#[test]
fn a_box_is_ticked_with_a_click_and_undone_alone() {
    let mut window = note();
    window.write("- [ ] a");
    // Return ends the list, and the box shows as one.
    window.press(Key::Enter, Mods::default());
    window.press(Key::Enter, Mods::default());
    window.write("b");
    let [x, y, _, height] = window.ui.text_line(NOTE, 0).unwrap().rect;
    window.click_at((x + 5.0, y + height / 2.0));
    window.write("c");
    assert!(notes(&window).contains(&"- [x] a\nbc".into()));
    window.press(Key::Tab, Mods::default());
    window.click_at((x + 5.0, y + height / 2.0));
    assert!(notes(&window).contains(&"- [ ] a\nbc".into()));
    window.press(Key::Command('z'), command());
    assert!(notes(&window).contains(&"- [x] a\nbc".into()));
}

#[test]
fn an_address_is_pasted_as_a_link() {
    let mut window = note();
    let board = rune::clipboard::memory();
    window.ui.use_clipboard(&board);
    window.write("water");
    window.press(Key::Command('a'), command());
    board.set_content(rune::ClipboardContent::new("https://nesso.how"));
    window.press(Key::Command('v'), command());
    window.press(Key::Command('v'), command());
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
    window.press(Key::Command('z'), command());
    assert!(notes(&window).contains(&"ab".into()));
    window.press(Key::Command('z'), command());
    assert_eq!(notes(&window).len(), 2);
}
