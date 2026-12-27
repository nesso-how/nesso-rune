//! The most characters a name can have, in the fields where it is written.

use super::*;

/// How the field of a name opens, with all of it selected.
type Open = fn(&mut Window);

const PANEL: Open = |w| {
    w.click_on("text-input", "Name");
    w.shortcut('a');
};
const MAP: Open = |w| w.press(Key::Enter);
const EXPLORER: Open = |w| {
    w.update(|nesso| {
        let project = nesso.explorer.open.clone().unwrap();
        nesso
            .handle
            .update(move |nesso, tx| nesso.explorer.rename(&project, tx));
    });
    w.shortcut('a');
};
const TYPE: Open = |w| w.click_on("text-input", "Type");

impl Window {
    /// The relations as they are.
    fn relations(&self) -> String {
        let document = self.ui.state.document().unwrap();
        format!("{:?}", nesso_host::ordered(document, "relation"))
    }

    fn says(&self, text: &str) -> bool {
        self.ui.accessibility_json().to_string().contains(text)
    }

    /// In the field with the cursor.
    fn paste_here(&mut self, text: String) {
        self.ui.paste(text);
        self.frame();
    }
}

#[test]
fn a_field_stops_at_the_limit_and_says_how_many_are_left() {
    for (scene, open, type_name, limit) in [
        ("concept", PANEL, "concept", 60),
        ("hidden-details", MAP, "concept", 60),
        ("concept", EXPLORER, "project", 70),
        ("relation", TYPE, "relation-type", 30),
    ] {
        let mut window = Window::scene(scene);
        open(&mut window);
        window.write(&"a".repeat(limit - 11));
        assert!(!window.says("left\""), "{scene}");
        window.write("è");
        assert!(window.says("10 characters left"), "{scene}");
        window.write(&"🌱".repeat(9));
        assert!(window.says("1 character left"), "{scene}");
        window.write("bcd");
        assert!(window.says(&format!("{limit} characters at most")));
        window.press(Key::Enter);
        let name = "a".repeat(limit - 11) + "è" + &"🌱".repeat(9) + "b";
        assert!(window.names(type_name).contains(&name), "{type_name}");
        assert!(!window.says("at most"), "{scene}");

        open(&mut window);
        window.paste_here("xy".repeat(limit));
        window.press(Key::Enter);
        let name = "xy".repeat(limit / 2);
        assert!(window.names(type_name).contains(&name), "{type_name}");
        assert_eq!(window.ui.state.refused, None);
    }
}

/// The selected concept, the open project, and a type of relation get a name longer than any command gives.
fn long_names(scene: &str) -> (Window, String) {
    let mut window = Window::scene(scene);
    let long = "long name ".repeat(9).trim().to_owned();
    let name = long.clone();
    window.update(move |nesso| {
        let folder = nesso.scene.clone().unwrap();
        let file = crate::scenes::backup(&folder);
        let backup = fs::read_to_string(&file).unwrap();
        fs::write(
            &file,
            backup
                .replace("Sugar", &name)
                .replace("Plants", &name)
                .replace(
                    "\"rdfs:label\":\"causes\"",
                    &format!("\"rdfs:label\":\"type of {name}\""),
                ),
        )
        .unwrap();
        let import = nesso_host::import::read(&file).unwrap();
        let imported =
            nesso.change(|storage, person| storage.import(import, person).map(|()| json!({})));
        imported.unwrap();
        let named = |all: Vec<std::sync::Arc<Record>>| {
            let found = all.iter().find(|it| it.text("name") == Some(&*name));
            found.unwrap().id.to_string()
        };
        let document = nesso.document().unwrap();
        let [project, concept] =
            ["project", "concept"].map(|it| named(nesso_host::ordered(document, it)));
        details::go(nesso, Some(project), Some(concept));
    });
    (window, long)
}

#[test]
fn a_longer_name_stays_until_it_changes() {
    for (scene, open, type_name) in [
        ("concept", PANEL, "concept"),
        ("hidden-details", MAP, "concept"),
        ("concept", EXPLORER, "project"),
    ] {
        let (mut window, long) = long_names(scene);
        let has = |window: &Window, name: &str| window.names(type_name).contains(&name.into());
        open(&mut window);
        // It can't grow.
        window.press(Key::End);
        window.write("b");
        window.press(Key::Enter);
        assert!(
            has(&window, &long) && window.ui.state.refused.is_none(),
            "{scene}"
        );

        open(&mut window);
        window.write("Short");
        window.press(Key::Enter);
        assert!(has(&window, "Short") && !has(&window, &long), "{scene}");
    }
}

#[test]
fn a_longer_type_stays_in_its_relation() {
    let (mut window, long) = long_names("concept");
    window.update(|nesso| {
        let concept = nesso.details.concept().unwrap().id.to_string();
        let document = nesso.document().unwrap();
        let of = nesso_host::records(document, "relation", Some(("source", &concept)));
        let relation = of[0].id.to_string();
        details::select(nesso, Some(relation));
    });
    let before = window.relations();
    for leave in [Key::Tab, Key::Enter, Key::Escape] {
        TYPE(&mut window);
        window.press(Key::End);
        window.write("b");
        assert!(window.says("30 characters at most"));
        window.press(leave.clone());
        window.press(Key::Tab);
        assert_eq!(window.ui.state.refused, None);
        assert_eq!(window.relations(), before, "{leave:?}");
    }
    assert!(
        window
            .names("relation-type")
            .contains(&format!("type of {long}"))
    );
}

#[test]
fn a_name_that_is_still_too_long_is_refused() {
    let (mut window, long) = long_names("concept");
    PANEL(&mut window);
    window.press(Key::End);
    window.press(Key::Backspace);
    window.press(Key::Enter);
    let refused = window.ui.state.refused.clone().unwrap();
    assert!(
        refused.contains("at most 60 characters, and it has 88"),
        "{refused}"
    );
    assert!(window.names("concept").contains(&long));
    PANEL(&mut window);
    window.press(Key::Escape);
    window.press(Key::Enter);
    assert!(window.names("concept").contains(&long));
}

#[test]
fn a_refused_inline_rename_keeps_the_draft_until_escape() {
    let (mut window, long) = long_names("concept");
    let mut draft = long.clone();
    draft.pop();
    for submit in [Key::Enter, Key::Tab] {
        EXPLORER(&mut window);
        window.press(Key::End);
        window.press(Key::Backspace);
        window.press(submit);
        let editor = window.ui.state.explorer.editor().expect("the draft stays");
        assert_eq!(editor.text, draft);
        window.click_on("text-input", &format!("Rename {long}"));
        window.press(Key::Escape);
        assert!(window.ui.state.explorer.editor().is_none());
        assert!(window.names("project").contains(&long));
    }
}

#[test]
fn a_concept_with_a_longer_name_is_copied_on_its_map() {
    let (mut window, long) = long_names("concept");
    window.click_at(window.place(&long));
    window.shortcut('c');
    window.paste(&long);
    let copies = window.names("concept").into_iter().filter(|it| *it == long);
    assert_eq!(copies.count(), 2);
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn a_new_concept_to_connect_to_has_the_same_limit() {
    let mut window = Window::scene("concept");
    window.shortcut('l');
    window.paste_here("xy".repeat(60));
    assert!(window.says("60 characters at most"));
    window.press(Key::Enter);
    assert!(window.names("concept").contains(&"xy".repeat(30)));
}

#[test]
fn what_is_left_stays_under_the_field_on_the_map() {
    let mut window = Window::scene("limit-map");
    for wheel in [0.0, 400.0, -900.0] {
        window.wheel((600.0, 300.0), wheel);
        let tree = window.ui.accessibility_json();
        let [left, top, width, height] = bounds(&tree, "Name", &["text-input"]).unwrap();
        let hint = find(&tree, "6 characters left", &["status"]).unwrap();
        assert!((left..left + width).contains(&hint.0), "{wheel}");
        let under = hint.1 - (top + height);
        assert!((0.0..40.0).contains(&under), "{wheel}: {under}");
    }
}
