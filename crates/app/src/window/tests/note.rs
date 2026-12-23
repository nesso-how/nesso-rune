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
    assert!(notes(&window).contains(&"- a **café** *b*\nc".into()));
    // The cursor steps over what is hidden, and takes nothing of it away.
    for _ in 0..3 {
        window.press(Key::Left, Mods::default());
    }
    window.write("!");
    assert!(notes(&window).contains(&"- a **café** *b!*\nc".into()));
    for _ in 0..10 {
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
