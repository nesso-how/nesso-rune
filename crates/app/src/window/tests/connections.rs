use super::*;

/// The names of its source, its type, and its target.
pub fn ends<'a>(document: &'a Document, relation: &Record) -> [&'a str; 3] {
    ["source", "type", "target"].map(|end| {
        let record = relation.reference(end).and_then(|id| document.get(id));
        record.and_then(|it| it.text("name")).unwrap_or("-")
    })
}

/// The relations, as "source > type > target".
pub fn relations(window: &Window) -> Vec<String> {
    let document = window.document();
    let relations = window.records("relation", None);
    let relations = relations.iter().map(|it| ends(document, it).join(" > "));
    let mut relations: Vec<_> = relations.collect();
    relations.sort();
    relations
}

/// Those of `relations` with `to` in place of `from`.
pub fn replaced(relations: &[String], from: &str, to: &str) -> Vec<String> {
    let mut changed: Vec<_> = relations.iter().map(|it| it.replace(from, to)).collect();
    changed.sort();
    changed
}

const SPACED: &str = "Spaced repetition > slows down > Forgetting curve";

#[test]
fn a_connection_opens_the_other_concept() {
    let mut window = Window::scene("connections");
    // Each row is only in the panel of the concept the other opens.
    for _ in 0..2 {
        window.click_on("list-item", "Spaced repetition, slows down");
        window.click_on("list-item", "Forgetting curve, slows down");
    }
}

/// Whether the panel shows the connections that leave the concept, and those that arrive.
fn lists(window: &Window) -> [bool; 2] {
    ["Connects to", "Connected from"].map(|name| window.shows(name, &["list"]))
}

#[test]
fn a_connection_is_in_the_list_of_its_direction() {
    let mut window = Window::scene("connections");
    assert_eq!(lists(&window), [true, true]);
    window.click_on("list-item", "Working memory");
    assert_eq!(lists(&window), [false, true]);
    window.click_on("list-item", "Forgetting curve");
    window.click_on("list-item", "Spaced repetition, slows down");
    assert_eq!(lists(&window), [true, false]);
}

#[test]
fn a_connection_outside_the_project_does_not_open() {
    let mut window = Window::scene("connections");
    window.click_on(
        "list-item",
        "Savings method for syllables, is measured in trials with",
    );
    assert_eq!(window.selected(), Some("Forgetting curve"));
}

#[test]
fn only_one_concept_alone_shows_its_connections() {
    let mut window = Window::scene("map");
    assert_eq!(lists(&window), [false, false]);
    window.click_on("label", "Memory");
    assert_eq!(lists(&window), [true, true]);
    window.shift_click("Sleep");
    assert_eq!(lists(&window), [false, false]);
}

#[test]
fn a_relation_shows_its_concepts_and_the_projects_with_both() {
    for (end, name) in [("From", "Spaced repetition"), ("To", "Forgetting curve")] {
        let mut window = Window::scene("relation");
        window.click_on("list-item", &format!("{end} {name}"));
        assert_eq!(window.selected(), Some(name));
    }

    let mut window = Window::scene("relation");
    let shown = |window: &Window| window.shows(METHODS, &["list-item"]);
    assert!(shown(&window));
    let details = &window.ui.state.details;
    let [spaced, methods] = [&details.concepts[1], &details.projects[1].0].map(|it| &*it.id);
    let leaves = json!({ "project": methods, "concept": spaced });
    window.run("project.remove-concept", leaves);
    assert!(!shown(&window));
    window.click("Invert");
    assert!(!shown(&window));
}

#[test]
fn a_relation_is_inverted_and_deleted() {
    let mut window = Window::scene("relation");
    window.click("Invert");
    let inverted = "Forgetting curve > slows down > Spaced repetition";
    assert!(relations(&window).contains(&inverted.into()));
    undo(&mut window);
    assert!(relations(&window).contains(&SPACED.into()));

    window.click("More");
    window.click_in_menu("Delete relation");
    assert_eq!(relations(&window).len(), 2);
    assert_eq!(window.names("concept").len(), 4);
}

#[test]
fn a_relation_cannot_become_like_another() {
    let mut window = Window::scene("relation");
    let [curve, spaced] = [0, 1].map(|i| &*window.ui.state.details.concepts[i].id);
    let twin = json!({ "source": spaced, "target": curve, "type": "needs" });
    window.run("relation.create", twin);
    window.click_on("text-input", "Type");
    window.write("needs");
    window.press(Key::Enter);
    let refused = window.ui.state.refused.as_deref();
    assert!(refused.unwrap().contains("choose another type"));
    assert!(relations(&window).contains(&SPACED.into()));
}

#[test]
fn the_type_of_a_relation_changes_and_goes_away() {
    let mut window = Window::scene("relation");
    window.click_on("text-input", "Type");
    window.write("measured");
    window.press(Key::Enter);
    let measured = "Spaced repetition > is measured in trials with > Forgetting curve";
    assert!(relations(&window).contains(&measured.into()));

    window.shortcut('z');
    assert!(relations(&window).contains(&SPACED.into()));
    let redo = Mods {
        shift: true,
        ..command()
    };
    window.press_with(redo, Key::Command('z'));
    assert!(relations(&window).contains(&measured.into()));

    // No relation uses the old type, so it isn't listed, but its name brings it back.
    window.click_on("text-input", "Type");
    window.write("SLOWS DOWN");
    window.press(Key::Enter);
    assert!(relations(&window).contains(&SPACED.into()));
    window.click("Clear type");
    assert!(relations(&window).contains(&"Spaced repetition > - > Forgetting curve".into()));
}

#[test]
fn a_ready_made_type_is_in_the_document_only_once_chosen() {
    let mut window = Window::scene("relation");
    assert!(!window.names("relation-type").contains(&"depends on".into()));
    let write = |window: &mut Window, typed, keys: &[Key], kind| {
        window.click_on("text-input", "Type");
        window.write(typed);
        for key in keys {
            window.press(key.clone());
        }
        let relation = format!("Spaced repetition > {kind} > Forgetting curve");
        assert!(relations(window).contains(&relation), "{typed}: {kind}");
    };
    // Enter alone never completes one.
    write(&mut window, "depends", &[Key::Enter], "depends");
    write(
        &mut window,
        "contra",
        &[Key::Down, Key::Enter],
        "contradicts",
    );

    // A whole name comes before a longer one in use: a ready-made one, then one in use, then the
    // one that the relation has.
    let [curve, spaced] = [0, 1].map(|i| window.ui.state.details.concepts[i].id.clone());
    let back = |kind| json!({ "source": *curve, "target": *spaced, "type": kind });
    window.run("relation.create", back("often depends on"));
    write(&mut window, "Depends on", &[Key::Enter], "depends on");
    window.run("relation.create", back("depends on"));
    write(&mut window, "often", &[Key::Enter], "often depends on");
    write(&mut window, "Depends on", &[Key::Enter], "depends on");
    write(&mut window, "DEPENDS ON", &[Key::Enter], "depends on");
}

#[test]
fn a_type_with_spaces_around_it_is_not_a_change() {
    let mut window = Window::scene("relation");
    window.click_on("text-input", "Type");
    window.write("slows down ");
    window.press(Key::Enter);
    window.press(Key::Tab);
    undo(&mut window);
    // What was undone is the relation, the last change of the scene.
    assert_eq!(relations(&window).len(), 2);
    assert!(window.ui.state.details.selected.is_empty());
}

#[test]
fn delete_takes_away_the_selected_relation_and_nothing_else() {
    let mut window = Window::scene("relation");
    window.press(Key::Delete);
    assert_eq!(relations(&window).len(), 2);
    assert_eq!(window.names("concept").len(), 4);
    assert!(window.ui.state.details.selected.is_empty());
}

#[test]
fn a_relation_stays_selected_only_where_both_its_concepts_are() {
    let mut window = Window::scene("relation");
    let selected = window.ui.state.details.selected.clone();
    window.click_on("list-item", METHODS);
    assert_eq!(explorer::title(&window.ui.state), METHODS);
    assert_eq!(window.ui.state.details.selected, selected);
    let nesso = &window.ui.state;
    let spaced = &*nesso.details.concepts[1].id;
    let leaves = json!({ "project": nesso.explorer.open, "concept": spaced });
    window.run("project.remove-concept", leaves);
    assert!(window.ui.state.details.selected.is_empty());
}

/// Connects the selected concept to the first result.
fn connect(window: &mut Window, query: &str) {
    window.shortcut('l');
    window.write(query);
    window.press(Key::Enter);
}

#[test]
fn a_concept_is_connected_to_another_of_the_project() {
    let mut window = Window::scene("concept");
    let concept = window.ui.state.details.selected.clone();
    // Even while writing.
    window.click_on("multiline-text-input", "Note");
    connect(&mut window, "spaced");
    let relation = "Forgetting curve > - > Spaced repetition";
    assert_eq!(relations(&window), [relation]);
    // It is selected, under the list of types.
    window.press(Key::Escape);
    window.click("Invert");
    let inverted = "Spaced repetition > - > Forgetting curve";
    assert_eq!(relations(&window), [inverted]);

    // So it isn't the same as this one.
    window.update(move |nesso| details::select(nesso, concept));
    connect(&mut window, "spaced");
    assert_eq!(relations(&window), [relation, inverted]);
    undo(&mut window);
    undo(&mut window);
    undo(&mut window);
    assert!(relations(&window).is_empty());
}

#[test]
fn a_concept_from_outside_joins_the_project_in_the_same_step() {
    let mut window = Window::scene("connections");
    let before = relations(&window);
    connect(&mut window, "savings");
    let relation = "Forgetting curve > - > Savings method for syllables";
    assert!(relations(&window).contains(&relation.into()));
    assert_eq!(window.here(), 4);
    window.click("Invert");
    undo(&mut window);
    undo(&mut window);
    assert_eq!(relations(&window), before);
    assert_eq!(window.here(), 3);
}

#[test]
fn a_concept_is_connected_to_a_new_one_in_one_step() {
    let mut window = Window::scene("concept");
    window.click("More");
    window.click_in_menu("Connect to…");
    // Another has it in its name, so creating it comes after.
    window.write("Memory");
    window.press(Key::Down);
    window.press(Key::Enter);
    assert_eq!(relations(&window), ["Forgetting curve > - > Memory"]);
    assert_eq!(window.here(), 4);
    // The cursor is in its type.
    window.write("shows");
    window.press(Key::Enter);
    assert_eq!(relations(&window), ["Forgetting curve > shows > Memory"]);
    window.shortcut('z');
    assert_eq!(relations(&window), ["Forgetting curve > - > Memory"]);
    window.shortcut('z');
    assert!(relations(&window).is_empty());
    assert_eq!(window.names("concept").len(), 3);
}

#[test]
fn connecting_again_selects_the_relation_that_is_there() {
    let mut window = Window::scene("connections");
    let before = relations(&window);
    connect(&mut window, "working");
    assert_eq!(relations(&window), before);
    assert_eq!(window.ui.state.refused, None);
    window.write("needs");
    window.press(Key::Enter);
    assert!(relations(&window).contains(&"Forgetting curve > needs > Working memory".into()));
    assert_eq!(relations(&window).len(), 3);
}

#[test]
fn only_a_concept_of_the_open_project_is_connected_and_never_to_itself() {
    for (scene, connects) in [
        ("concept", true),
        ("explorer", false),
        ("relation", false),
        ("concept-alone", false),
    ] {
        let mut window = Window::scene(scene);
        window.shortcut('l');
        assert_eq!(window.ui.state.search.list.is_open(), connects, "{scene}");
        if connects {
            window.write("forgetting curve");
            assert!(!window.shows("Forgetting curve", &["list-box-option"]));
        }
    }
}
