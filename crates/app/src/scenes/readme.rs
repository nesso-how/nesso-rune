//! What the animation in the README starts from. `scripts/animation.py` plays it.

use super::{ask, connect, create, empty, place};
use crate::{details, window::Nesso, window::now};
use nesso_host::records;
use serde_json::json;

/// With the place on the map and the color.
const CONCEPTS: [(&str, i32, i32, &str); 12] = [
    ("Curiosity", 20, 0, "peach"),
    ("Questions", 280, 0, "peach"),
    ("Exploration", 280, 120, "peach"),
    ("Connections", 280, 240, "sage"),
    ("Understanding", 280, 380, "sage"),
    ("Long-term memory", 0, 380, "lavender"),
    ("Retrieval practice", 0, 500, "sky"),
    ("Spaced repetition", 0, 560, "sky"),
    ("Interleaving", 0, 620, "sky"),
    ("Explaining", 540, 320, "sand"),
    ("Problem solving", 540, 380, "sand"),
    ("Transfer", 540, 440, "sand"),
];

const RELATIONS: [(&str, &str, &str); 11] = [
    ("Curiosity", "sparks", "Questions"),
    ("Questions", "guide", "Exploration"),
    ("Exploration", "reveals", "Connections"),
    ("Connections", "deepen", "Understanding"),
    ("Retrieval practice", "strengthens", "Long-term memory"),
    ("Spaced repetition", "strengthens", "Long-term memory"),
    ("Interleaving", "strengthens", "Long-term memory"),
    ("Long-term memory", "supports", "Understanding"),
    ("Understanding", "enables", "Explaining"),
    ("Understanding", "enables", "Problem solving"),
    ("Understanding", "enables", "Transfer"),
];

/// What the agent adds. The animation then writes the note of the first one, and connects it to
/// "Understanding".
const BY_AGENT: [(&str, i32, i32, &str); 3] = [
    ("Feedback", 280, 540, "rose"),
    ("Mistakes", 540, 540, "rose"),
    ("Reflection", 540, 610, "rose"),
];

pub fn readme(nesso: &mut Nesso) {
    empty(nesso);
    let project = create(nesso, "project", json!({ "name": "Learning" }));
    let concepts = CONCEPTS.map(|it| draw(nesso, &project, it));
    let find = |name| {
        let at = CONCEPTS.iter().position(|it| it.0 == name);
        &concepts[at.expect("it is one of them")]
    };
    let note = "Being able to **explain** how ideas relate, recognize patterns, and apply them in \
                *new situations*.";
    let understanding = json!({ "id": find("Understanding"), "note": note });
    nesso.run("concept.update", understanding);
    for (source, kind, target) in RELATIONS {
        connect(nesso, find(source), find(target), kind);
    }
    let others = [
        ("Curiosity loop", ["Curiosity", "Questions", "Exploration"]),
        (
            "Study habits",
            ["Retrieval practice", "Spaced repetition", "Interleaving"],
        ),
        (
            "Applying ideas",
            ["Understanding", "Explaining", "Transfer"],
        ),
    ];
    for (name, concepts) in others {
        let project = create(nesso, "project", json!({ "name": name }));
        for name in concepts {
            let both = json!({ "project": project, "concept": find(name) });
            nesso.run("project.add-concept", both);
        }
    }
    let ratings = [
        ("Understanding", 20, 3),
        ("Connections", 3, 2),
        ("Long-term memory", 2, 3),
        ("Questions", 2, 3),
        ("Curiosity", 2, 3),
    ];
    for (name, days, rating) in ratings {
        let at = now() - days * 24 * 60 * 60_000;
        let rating = json!({ "concept": find(name), "rating": rating, "at": at });
        nesso.run("review.rate", rating);
    }
    let [feedback, mistakes, reflection] = BY_AGENT.map(|it| draw(nesso, &project, it));
    connect(nesso, &feedback, &mistakes, "corrects");
    connect(nesso, &feedback, &reflection, "prompts");
    // The animation does them again, as if the agent made them once it is allowed to. They are three
    // for each concept, and the two relations.
    for _ in 0..3 * 3 + 2 {
        nesso.run("history.undo", json!({}));
    }
    ask(nesso);
    details::go(nesso, Some(project), None);
    nesso.view = Some("maps.views.map".into());
    // More room for the map in a small image.
    nesso.sidebar.set_width(200.0);
    nesso.details.pane.set_width(240.0);
}

/// Puts a concept on the map, with its color.
fn draw(nesso: &mut Nesso, project: &str, (name, x, y, color): (&str, i32, i32, &str)) -> String {
    let concept = place(nesso, project, name, x, y);
    let document = nesso.document().expect("the scene is open");
    let memberships = records(document, "membership", None);
    let mut memberships = memberships.iter();
    let membership = memberships
        .find(|it| it.reference("concept").is_some_and(|it| **it == *concept))
        .expect("it is in the project");
    let bold = ["Understanding", "Long-term memory"].contains(&name);
    let membership = &*membership.id;
    let style = json!({ "membership": membership, "color": color, "bold": bold });
    nesso.run("maps.style", style);
    concept
}
