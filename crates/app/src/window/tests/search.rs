use super::*;

const METHODS: &str = "Methods of research in the cognitive sciences";

/// The results on screen, in order.
fn results(window: &Window) -> Vec<String> {
    fn options(node: &rune::rune_json::Value, names: &mut Vec<String>) {
        if node["role"] == "list-box-option" {
            names.push(node["name"].as_str().unwrap().into());
        }
        let children = node.as_array().or_else(|| node["children"].as_array());
        for child in children.into_iter().flatten() {
            options(child, names);
        }
    }
    let mut names = Vec::new();
    options(&window.ui.accessibility_json(), &mut names);
    names
}

fn search(window: &mut Window, query: &str) {
    window.press(Key::Command('k'), command());
    window.write(query);
}

fn selected(window: &Window) -> Option<&str> {
    let details = &window.ui.state.details;
    let concepts = details.concepts.iter();
    let mut selected = concepts.filter(|c| Some(&*c.id) == details.selected.as_deref());
    selected.next()?.text("name")
}

#[test]
fn projects_are_listed_as_in_the_explorer_until_something_is_typed() {
    let mut window = Window::scene("explorer");
    window.update(|nesso| {
        for name in ["A", "B", "C", "D", "E"] {
            nesso.run("project.create", json!({ "name": name }));
        }
    });
    search(&mut window, "");
    let first = results(&window);
    assert_eq!(first.len(), 8);
    assert_eq!(first[..2], ["Memory", METHODS]);

    window.write("mem");
    assert_eq!(results(&window), ["Memory", "Working memory"]);
    window.press(Key::Escape, Mods::default());
    assert!(results(&window).is_empty());
}

#[test]
fn a_result_opens_from_the_keyboard() {
    let mut window = Window::scene("explorer");
    search(&mut window, "");
    window.press(Key::Down, Mods::default());
    window.press(Key::Enter, Mods::default());
    assert_eq!(explorer::title(&window.ui.state), METHODS);

    // It stays in the open project if it is there, even if another comes first.
    search(&mut window, "curve");
    window.press(Key::Enter, Mods::default());
    assert_eq!(explorer::title(&window.ui.state), METHODS);
    assert_eq!(selected(&window), Some("Forgetting curve"));

    search(&mut window, "spaced");
    window.press(Key::Enter, Mods::default());
    assert_eq!(explorer::title(&window.ui.state), "Memory");
    assert_eq!(selected(&window), Some("Spaced repetition"));
}

#[test]
fn a_concept_in_no_project_can_be_found_and_added_to_one() {
    let mut window = Window::scene("explorer");
    window.update(|nesso| {
        nesso.run("concept.create", json!({ "name": "Attention" }));
    });
    search(&mut window, "attention");
    window.press(Key::Enter, Mods::default());
    assert_eq!(window.ui.state.explorer.open, None);
    let concept = window.ui.state.details.selected.clone();
    assert!(concept.is_some());
    window.press(Key::Delete, Mods::default());
    assert_eq!(window.names("concept").len(), 4);

    for project in ["Memory", METHODS] {
        window.click_on("list-item", "Add to project");
        assert!(results(&window).contains(&project.to_owned()));
        window.write(project);
        window.press(Key::Enter, Mods::default());
        window.click_on("list-item", "Add to project");
        assert!(!results(&window).contains(&project.to_owned()));
        window.press(Key::Escape, Mods::default());
    }
    assert_eq!(window.ui.state.details.selected, concept);
    assert_eq!(window.ui.state.explorer.open, None);
    assert_eq!(window.ui.state.details.projects.len(), 2);
    undo(&mut window);
    assert_eq!(window.ui.state.details.projects.len(), 1);
}

#[test]
fn an_open_search_keeps_the_keys_from_the_document() {
    let mut window = Window::scene("concept");
    window.click_on("multiline-text-input", "Note");
    window.write("Mine");
    search(&mut window, "");
    assert!(notes(&window).iter().any(|note| note.contains("Mine")));
    window.press(Key::Command('z'), command());
    window.press(Key::Delete, Mods::default());
    window.press(Key::Backspace, Mods::default());
    window.press(Key::Escape, Mods::default());
    assert!(notes(&window).iter().any(|note| note.contains("Mine")));
    assert_eq!(window.ui.state.details.concepts.len(), 3);
    assert_eq!(selected(&window), Some("Forgetting curve"));
}

#[test]
fn without_its_project_a_concept_stays_selected_and_a_relation_does_not() {
    for (scene, stays) in [("concept", true), ("relation", false)] {
        let mut window = Window::scene(scene);
        assert_eq!(window.ui.state.details.projects.len(), 2);
        window.update(|nesso| {
            let open = nesso.explorer.open.clone();
            nesso.run("project.delete", json!({ "id": open }));
        });
        assert_eq!(window.ui.state.explorer.open, None);
        assert_eq!(window.ui.state.details.selected.is_some(), stays);
    }
}
