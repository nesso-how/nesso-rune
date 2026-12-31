//! The Review plugin, and choosing between the views of plugins.

use super::{components::says, *};
use rune_psychoscript::{Data, Script, Sources};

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
    let code = r#"import { interval, next } from "./fsrs";
        export function days(ratings) {
            let memory = null;
            for (const [after, rating] of JSON.parse(ratings)) memory = next(memory, after, rating);
            return interval(memory, 0.9);
        }"#;
    let fsrs = include_str!("../../../../../plugins/review/fsrs.ts");
    let script = Script::new("test", Sources::single(code).with("fsrs.ts", fsrs));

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
        let reply = script
            .query("days", [Data::String(ratings.into())])
            .unwrap();
        let ours = reply.as_f64().unwrap();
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
fn the_dates_follow_every_change_of_the_ratings() {
    let mut window = Window::scene("review");
    let id = window.concept("Attention");
    // Its only rating, first with another value, then at another time.
    let changes = ["rating: 1", "at: it.fields.at - 60 * 864e5"].map(|fields| {
        format!(
            "nesso.apply(nesso.list('{RATINGS}', {{ concept: {{ '@id': '{id}' }} }})
                .map((it) => ({{ update: it.id, fields: {{ {fields} }} }})))"
        )
    });
    let mut last = says(&window);
    for code in changes.map(Some).into_iter().chain([None, None]) {
        match code {
            Some(code) => window.update(move |nesso| {
                let plugins = nesso.plugins.clone();
                nesso.change(|storage, person| plugins.run_script(&code, person, storage));
            }),
            None => undo(&mut window),
        }
        let shown = says(&window);
        assert_ne!(shown, last);
        // The same as from nothing.
        window.update(|nesso| nesso.start(crate::plugins::bundled()));
        assert_eq!(says(&window), shown);
        last = shown;
    }
}

#[test]
fn a_concept_with_nothing_left_to_recall_leaves_the_round() {
    let mut window = round();
    assert_eq!(question(&window), "Attention");
    let id = window.concept("Attention");
    window.run("concept.update", json!({ "id": id, "note": "" }));
    for end in ["source", "target"] {
        for relation in window.records("relation", Some((end, &id))) {
            window.run("relation.delete", json!({ "id": *relation.id }));
        }
    }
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
    window.open_new_project();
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
