//! The Review plugin, and choosing between the views of plugins.

use super::{components::says, *};
use nesso_host::Sources;

const RATINGS: &str = "review.answer";

/// In a round, at the first question.
fn round() -> Window {
    let mut window = Window::scene("review");
    window.write(" ");
    window
}

fn question(window: &Window) -> String {
    let says = says(window);
    let (_, after) = says.split_once(" left\n").expect("a round");
    let lines = after.lines().filter(|line| !line.is_empty());
    // The bar repeats its label.
    let mut lines = lines.filter(|line| !line.ends_with(" left"));
    lines.next().unwrap().into()
}

#[test]
fn the_dates_are_those_of_ts_fsrs() {
    // From ts-fsrs 6.0.0: the ratings, each with the days since the last, and the days after them.
    let cases = [
        ("[[0, 1]]", 0.00003827564746804539),
        ("[[0, 2]]", 0.5974611740746611),
        ("[[0, 3]]", 4.777721809269842),
        ("[[0, 4]]", 53.86951316227522),
        ("[[0, 4], [60, 1], [0.02, 1], [1, 2]]", 0.03594982848606535),
        (
            "[[0, 1], [0.003, 3], [1, 3], [4, 3], [15, 3]]",
            23.437240431580552,
        ),
        (
            "[[0, 3], [0.007, 3], [3, 1], [0.01, 3], [2.5, 4], [9, 2], [30, 3]]",
            11.544046282708958,
        ),
    ];
    for (ratings, days) in cases {
        let code = format!(
            "import {{ Text }} from \"nesso\"; import {{ interval, next }} from \"./fsrs\";
            let memory = null;
            for (const [after, rating] of {ratings}) memory = next(memory, after, rating);
            export const views = {{ view: () => <Text>days {{interval(memory, 0.9)}}</Text> }};"
        );
        let package = r#"{ "nesso": { "api": "0.1", "id": "test", "label": "Test",
            "views": { "view": { "label": "Test" } } } }"#;
        let fsrs = include_str!("../../../../../plugins/review/fsrs.ts");
        let files = Sources::new().with("package.json", package);
        let files = files.with("init.tsx", code).with("fsrs.ts", fsrs);
        let mut window = Window::scene("concept");
        window.update(move |nesso| map::enable(nesso, files));
        let says = says(&window);
        let ours = says.lines().find_map(|line| line.strip_prefix("days "));
        let ours: f64 = ours.expect(&says).parse().unwrap();
        assert!(
            (ours / days - 1.0).abs() < 0.002,
            "{ratings}: {ours}, not {days}"
        );
    }
}

#[test]
fn a_round_goes_on_until_everything_is_recalled() {
    let mut window = round();
    let before = window.count(RATINGS);
    assert!(says(&window).contains("7 left"));
    // First the one that is due since longer. Its answer isn't in the view, nor in the panel.
    assert_eq!(question(&window), "Attention");
    assert!(!says(&window).contains("Cognitive load"));
    assert!(!says(&window).contains("it is limited"));
    // It can't be rated before the answer.
    window.write("3");
    assert_eq!(window.count(RATINGS), before);

    window.write(" ");
    assert!(says(&window).contains("Cognitive load"));
    assert!(says(&window).contains("it is limited"));
    window.click("Edit");
    assert_eq!(window.selected(), Some("Attention"));
    // Forgotten: it comes back as the last one.
    window.write("1");
    assert_eq!(window.selected(), None);
    assert_eq!(window.count(RATINGS), before + 1);
    assert!(says(&window).contains("7 left"));
    let mut order = Vec::new();
    for left in (1..=7).rev() {
        assert!(says(&window).contains(&format!("{left} left")));
        order.push(question(&window));
        window.write(" 3");
    }
    assert_eq!(
        order,
        [
            "Sleep",
            "Cognitive load",
            "Episodic memory",
            "Exercise",
            "Semantic memory",
            "Working memory",
            "Attention"
        ]
    );
    assert!(says(&window).contains("7 concepts reviewed"));
    assert!(says(&window).contains("Forgotten at first: Attention"));
    assert!(says(&window).contains("Nothing to review now"));
}

#[test]
fn undo_takes_back_a_rating_and_shows_its_concept_again() {
    let mut window = round();
    let before = window.count(RATINGS);
    window.write(" 3");
    assert_eq!(question(&window), "Sleep");
    undo(&mut window);
    assert_eq!(window.count(RATINGS), before);
    assert_eq!(question(&window), "Attention");
    assert!(says(&window).contains("it is limited"));
}

#[test]
fn a_concept_with_nothing_left_to_recall_leaves_the_round() {
    let mut window = round();
    assert_eq!(question(&window), "Attention");
    window.update(|nesso| {
        let document = nesso.document().unwrap();
        let concepts = document.list("concept", &Fields::new()).unwrap();
        let mut concepts = concepts.iter();
        let attention = concepts.find(|it| it.text("name") == Some("Attention"));
        let id = attention.unwrap().id.to_string();
        let relations = document.list("relation", &Fields::new()).unwrap();
        nesso.run("concept.update", json!({ "id": id, "note": "" }));
        for relation in relations {
            if ["source", "target"]
                .iter()
                .any(|end| **relation.reference(end).unwrap() == *id)
            {
                nesso.run("relation.delete", json!({ "id": *relation.id }));
            }
        }
    });
    assert_eq!(question(&window), "Sleep");
}

#[test]
fn a_round_can_end_before() {
    let mut window = round();
    window.write(" 3");
    window.press(Key::Escape);
    assert!(says(&window).contains("1 of 7 concepts reviewed"));
    assert!(says(&window).contains("6 to review"));
    // Another project isn't in the round.
    window.write(" ");
    assert!(says(&window).contains("6 left"));
    window.update(|nesso| {
        let project = nesso.run("project.create", json!({ "name": "Empty" }));
        let id = project.unwrap()["id"].as_str().unwrap().to_owned();
        crate::details::go(nesso, Some(id), None);
    });
    assert!(says(&window).contains("Nothing to review now"));
}

#[test]
fn a_rating_is_from_1_to_4() {
    let mut window = Window::scene("review");
    let before = window.count(RATINGS);
    window.update(|nesso| {
        let concept = nesso.details.concepts[0].id.to_string();
        for rating in [0.0, 2.5, 5.0] {
            let rate = json!({ "concept": concept, "rating": rating });
            assert!(nesso.run("review.rate", rate).is_none());
        }
    });
    assert_eq!(window.count(RATINGS), before);
}

#[test]
fn the_view_stays_the_chosen_one() {
    let mut window = Window::scene("map");
    let is_review = |window: &Window| says(window).contains("to review");
    assert!(!is_review(&window));
    window.click_on("tab", "Review");
    assert!(is_review(&window));
    // The tab doesn't keep the keys of the view.
    window.write(" ");
    assert!(says(&window).contains("Show answer"));
    window.press(Key::Escape);
    assert!(is_review(&window));
    // Only the map can show where a name is written.
    window.click("New concept");
    window.write("Rest");
    window.press(Key::Enter);
    assert!(window.names("concept").contains(&"Rest".into()));
    // In another project too.
    window.click_on("list-item", "Graph, 9 concepts");
    window.click_on("tree-item", "Memory");
    assert!(is_review(&window));
    window.click_on("tab", "Map");
    assert!(!is_review(&window));
}
