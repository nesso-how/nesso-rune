use super::*;

/// The relations, as "source > type > target".
fn relations(window: &Window) -> Vec<String> {
    let Phase::Open(storage) = &window.ui.state.phase else {
        panic!("the document isn't open");
    };
    let document = storage.document();
    let relations = document.list("relation", &Fields::new()).unwrap();
    let mut relations: Vec<_> = relations
        .iter()
        .map(|relation| {
            ["source", "type", "target"]
                .map(|end| {
                    let record = relation.reference(end).and_then(|id| document.get(id));
                    record.and_then(|r| r.text("name")).unwrap_or("-")
                })
                .join(" > ")
        })
        .collect();
    relations.sort();
    relations
}

fn key(window: &mut Window, key: Key) {
    window.press(key, Mods::default());
}

const SPACED: &str = "Spaced repetition > slows down > Forgetting curve";

#[test]
fn a_connection_opens_the_other_concept() {
    let mut window = Window::scene("connections");
    // Each row is only in the panel of the concept the other opens.
    for _ in 0..2 {
        window.click_on("list-item", "Spaced repetition slows down");
        window.click_on("list-item", "slows down Forgetting curve");
    }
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
    window.update(|nesso| {
        let [curve, spaced] = [0, 1].map(|i| nesso.details.concepts[i].id.to_string());
        let twin = json!({ "source": spaced, "target": curve, "type": "needs" });
        nesso.run("relation.create", twin);
    });
    window.click_on("text-input", "Type");
    window.write("needs");
    key(&mut window, Key::Enter);
    let refused = window.ui.state.refused.as_deref();
    assert!(refused.unwrap().contains("choose another type"));
    assert!(relations(&window).contains(&SPACED.into()));
}

#[test]
fn the_type_of_a_relation_changes_and_goes_away() {
    let mut window = Window::scene("relation");
    window.click_on("text-input", "Type");
    window.write("measured");
    key(&mut window, Key::Enter);
    let measured = "Spaced repetition > is measured with > Forgetting curve";
    assert!(relations(&window).contains(&measured.into()));

    window.press(Key::Command('z'), command());
    assert!(relations(&window).contains(&SPACED.into()));
    let redo = Mods {
        shift: true,
        ..command()
    };
    window.press(Key::Command('z'), redo);
    assert!(relations(&window).contains(&measured.into()));

    // No relation uses the old type, so it isn't listed, but its name brings it back.
    window.click_on("text-input", "Type");
    window.write("SLOWS DOWN");
    key(&mut window, Key::Enter);
    assert!(relations(&window).contains(&SPACED.into()));
    window.click("Clear type");
    assert!(relations(&window).contains(&"Spaced repetition > - > Forgetting curve".into()));
}

#[test]
fn a_type_with_spaces_around_it_is_not_a_change() {
    let mut window = Window::scene("relation");
    window.click_on("text-input", "Type");
    window.write("slows down ");
    key(&mut window, Key::Enter);
    key(&mut window, Key::Tab);
    undo(&mut window);
    // What was undone is the relation, the last change of the scene.
    assert_eq!(relations(&window).len(), 2);
    assert_eq!(window.ui.state.details.selected, None);
}

#[test]
fn delete_takes_away_the_selected_relation_and_nothing_else() {
    let mut window = Window::scene("relation");
    key(&mut window, Key::Delete);
    assert_eq!(relations(&window).len(), 2);
    assert_eq!(window.names("concept").len(), 4);
    assert_eq!(window.ui.state.details.selected, None);
}

#[test]
fn a_relation_stays_selected_only_where_both_its_concepts_are() {
    let mut window = Window::scene("relation");
    let selected = window.ui.state.details.selected.clone();
    let methods = "Methods of research in the cognitive sciences";
    window.click_on("list-item", methods);
    assert_eq!(explorer::title(&window.ui.state), methods);
    assert_eq!(window.ui.state.details.selected, selected);
    let project = window.ui.state.explorer.open.clone();
    window.update(move |nesso| {
        let spaced = nesso.details.concepts[1].id.to_string();
        let leaves = json!({ "project": project, "concept": spaced });
        nesso.run("project.remove-concept", leaves);
    });
    assert_eq!(window.ui.state.details.selected, None);
}
