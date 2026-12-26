use super::*;

fn file(window: &Window) -> PathBuf {
    window.ui.state.data_folder().join("settings.json")
}

fn saved(window: &mut Window) -> Json {
    window.wait(|nesso| nesso.settings.saving.is_empty());
    serde_json::from_slice(&fs::read(file(window)).unwrap()).unwrap()
}

/// The language isn't changed to another: the other tests run together with this one, in English.
#[test]
fn a_choice_applies_once_saved_and_keeps_what_is_written() {
    let mut window = Window::scene("concept");
    window.click_on("text-input", "Name");
    window.write("s");
    window.click("Settings");
    window.click_on("radio-button", "Mist");
    window.click_on("radio-button", "Dark");
    let expected = json!({ "theme": "mist", "dark": true });
    assert_eq!(saved(&mut window), expected);
    let mist = theme(true).c.bg_base;

    window.click_on("radio-button", "Paper");
    window.click_on("radio-button", "System");
    assert_eq!(saved(&mut window), json!({ "theme": "paper" }));
    assert!(theme(true).c.bg_base != mist);
    assert_eq!(window.ui.state.settings.choices.dark, None);

    let before = Rc::as_ptr(&window.ui.state.plugins);
    window.click_on("combo-box", "Language");
    window.click_on("list-box-option", "English");
    assert_eq!(
        saved(&mut window),
        json!({ "theme": "paper", "language": "en" })
    );
    assert!(Rc::as_ptr(&window.ui.state.plugins) != before);
    // Any command saves it, if it is still in its field.
    window.run("project.create", json!({ "name": "Biology" }));
    assert!(
        window
            .names("concept")
            .contains(&"Forgetting curves".into())
    );
}

#[test]
fn plugins_still_answer_after_a_change_of_language() {
    let mut window = Window::scene("concept");
    window.click("Settings");
    window.click_on("combo-box", "Language");
    window.click_on("list-box-option", "English");
    saved(&mut window);
    window.click("Close");
    window.click("Bold");
    let nodes = window.records("maps.node", None);
    assert!(nodes.iter().any(|node| node.fields.contains_key("bold")));
}

#[test]
fn a_plugin_turned_off_leaves_the_window_and_comes_back() {
    let mut window = Window::scene("review");
    let node = window.records("maps.node", None).len();
    let tabs = |window: &Window| window.shows("Map", &["tab"]) || window.shows("Review", &["tab"]);
    assert!(tabs(&window));
    window.click("Settings");
    window.click_on("list-item", "Plugins");
    window.click_on("switch", "Review");
    let off = json!({ "plugins": { "review": false } });
    assert_eq!(saved(&mut window), off);
    // The other view takes its place.
    let view = |window: &Window| crate::center::shown(&window.ui.state).map(|it| it.id.clone());
    assert_eq!(view(&window).as_deref(), Some("maps.views.map"));
    window.click_on("switch", "Maps");
    saved(&mut window);
    assert_eq!(view(&window), None);
    assert!(!tabs(&window));
    assert_eq!(window.records("maps.node", None).len(), node);

    window.click_on("switch", "Maps");
    window.click_on("switch", "Review");
    assert_eq!(saved(&mut window), json!({ "plugins": {} }));
    assert_eq!(view(&window).as_deref(), Some("review.views.review"));
}

/// Also over the map, which goes away with its field.
#[test]
fn what_is_written_stays_when_a_plugin_is_turned_off() {
    let mut window = Window::scene("hidden-details");
    window.press(Key::Enter);
    assert!(window.shows("Name", &["text-input"]));
    window.write("Sleep");
    window.update(|nesso| crate::settings::choose(nesso, "plugins", json!({ "maps": false })));
    saved(&mut window);
    window.run("project.create", json!({ "name": "Biology" }));
    assert!(window.names("concept").contains(&"Sleep".into()));
}

#[test]
fn a_mistake_in_the_settings_turns_no_plugin_on() {
    let window = Window::scene("concept");
    let settings = json!({ "theme": true, "plugins": { "review": false } });
    fs::write(file(&window), settings.to_string()).unwrap();
    let (choices, error) = crate::settings::read(&window.ui.state.data_folder());
    assert_eq!(choices.off, ["review".to_owned()].into());
    assert_eq!(choices.updates, Some(false));
    assert!(error.unwrap().reason.unwrap().contains("theme"));
}

#[test]
fn a_choice_that_cannot_be_saved_does_not_apply() {
    let mut window = Window::scene("settings-unreadable");
    let before = theme(false).c.bg_base;

    window.click_on("radio-button", "Mist");
    window.wait(|nesso| nesso.settings.saving.is_empty());
    window.frame();
    let nesso = &window.ui.state;
    assert!(nesso.refused.as_ref().unwrap().contains("settings.json"));
    assert_eq!(nesso.settings.choices, Default::default());
    assert_eq!(theme(false).c.bg_base, before);
    assert_eq!(fs::read_to_string(file(&window)).unwrap(), "{ theme");
}

#[test]
fn the_messages_over_the_settings_can_be_pressed_with_the_pointer_and_the_keyboard() {
    let refused = |window: &mut Window| {
        window.update(|nesso| nesso.refused = Some("why".into()));
    };
    for zoom in [0, 2] {
        let mut window = Window::scene("settings-backups");
        window.update(move |nesso| nesso.zoom = crate::zoom::Zoom::new(zoom));
        refused(&mut window);
        // Back from the first thing in the dialog.
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        window.press_with(shift, Key::Tab);
        window.press(Key::Text(" ".into()));
        assert_eq!(window.ui.state.refused, None);

        refused(&mut window);
        // Its button comes before the one of the dialog.
        window.click("Close");
        assert_eq!(window.ui.state.refused, None);
        assert_eq!(window.ui.state.settings.page, Some(2));

        refused(&mut window);
        window.click_at((20.0, 300.0));
        assert_eq!(window.ui.state.settings.page, None);
    }
}

#[test]
fn a_backup_under_a_message_can_be_restored_only_once_out_of_it() {
    let mut window = Window::scene("settings-backups-full");
    window.ui.set_viewport((900.0, 480.0), 1.0);
    window.frame();
    let oldest = nesso_host::storage::backups(&window.ui.state.data_folder());
    let oldest = nesso_ui::language::date(oldest.unwrap().pop().unwrap().date);
    let restore = format!("Restore: {oldest}");
    window.click(&restore);
    assert!(window.ui.state.question.is_none());

    window.ui.wheel_xy(500.0, 200.0, 0.0, -5000.0);
    window.frame();
    window.click(&restore);
    assert!(window.ui.state.question.is_some());
}

#[test]
fn the_settings_open_and_close_with_the_keyboard() {
    let mut window = Window::scene("concept");
    let page = |window: &Window| window.ui.state.settings.page;
    window.shortcut(',');
    assert_eq!(page(&window), Some(0));
    // They keep the keys for themselves.
    window.shortcut('k');
    assert!(!window.ui.state.search.list.is_open());
    window.click_on("list-item", "About");
    assert_eq!(page(&window), Some(5));
    window.press(Key::Escape);
    assert_eq!(page(&window), None);

    window.click("Settings");
    window.click("Close");
    assert_eq!(page(&window), None);
    window.click("Settings");
    window.click_at((20.0, 300.0));
    assert_eq!(page(&window), None);

    window.shortcut('k');
    window.shortcut(',');
    assert_eq!(page(&window), None);
}
