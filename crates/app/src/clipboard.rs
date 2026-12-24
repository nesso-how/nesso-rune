//! Copying concepts, and pasting them in another project: the same ones, because they are shared.

use crate::{
    details::{run_each, select},
    explorer::name,
    window::Nesso,
};
use rune::Tx;
use rune::machine::{Attempt, Effects, Seq};
use serde_json::json;
use std::{collections::BTreeSet, mem};

#[derive(Default)]
pub struct Clipboard {
    phase: Phase,
    attempts: Seq,
}

/// The system's clipboard has only the names. So before a paste it is read, to know whether
/// something else was copied since.
#[derive(Default)]
enum Phase {
    #[default]
    Empty,
    Copied(Copied),
    Reading {
        copied: Copied,
        attempt: Attempt,
        /// Where to paste.
        project: String,
    },
}

#[derive(Clone)]
struct Copied {
    concepts: Vec<String>,
    /// One per line, as written on the system's clipboard.
    names: String,
}

enum Event {
    Copy(Copied),
    /// In this project.
    Paste(String),
    /// The text read, or None if there was nothing to read, and the project open now.
    Read(Attempt, Option<String>, Option<String>),
}

enum Effect {
    Write(String),
    Read(Attempt),
    /// These concepts, to the open project.
    Add(Vec<String>),
    Refuse,
}

fn step(phase: &mut Phase, attempts: &mut Seq, event: Event) -> Effects<Effect> {
    let (next, effects) = match (mem::take(phase), event) {
        (_, Event::Copy(copied)) => {
            let write = Effect::Write(copied.names.clone());
            (Phase::Copied(copied), Effects::one(write))
        }
        (Phase::Copied(copied) | Phase::Reading { copied, .. }, Event::Paste(project)) => {
            let attempt = attempts.next();
            let next = Phase::Reading {
                copied,
                attempt,
                project,
            };
            (next, Effects::one(Effect::Read(attempt)))
        }
        (
            Phase::Reading {
                copied,
                attempt,
                project,
            },
            Event::Read(answered, text, open),
        ) if attempt == answered => {
            let effects = match text {
                _ if open != Some(project) => Effects::none(),
                None => Effects::one(Effect::Refuse),
                Some(text) if lines(&text) == lines(&copied.names) => {
                    Effects::one(Effect::Add(copied.concepts.clone()))
                }
                Some(_) => Effects::none(),
            };
            (Phase::Copied(copied), effects)
        }
        (phase, _) => (phase, Effects::none()),
    };
    *phase = next;
    effects
}

/// Some systems change how lines end, or add an end to the last.
fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end_matches('\n').to_owned()
}

fn handle(nesso: &mut Nesso, event: Event, tx: &mut Tx) {
    let Clipboard { phase, attempts } = &mut nesso.clipboard;
    for effect in step(phase, attempts, event) {
        match effect {
            Effect::Write(names) => tx.copy(names),
            Effect::Read(attempt) => tx.read_clipboard(move |nesso: &mut Nesso, content, tx| {
                // Pasting changes the selection, which a question or a menu can be about.
                let open = nesso.explorer.open.clone();
                let open = open.filter(|_| !nesso.has_dialog() && !nesso.has_menu());
                let text = (!content.is_empty()).then(|| content.text().to_owned());
                handle(nesso, Event::Read(attempt, text, open), tx);
            }),
            Effect::Add(concepts) => add(nesso, concepts),
            Effect::Refuse => {
                let why = "The clipboard is empty or can't be read; copy the concepts again";
                nesso.refused = Some(why.into());
            }
        }
    }
}

/// Copies the selected concepts, and those of the selected relations. False if there are none.
pub fn copy(nesso: &mut Nesso, tx: &mut Tx) -> bool {
    let details = &nesso.details;
    let relations = details.selected_relations();
    let ends = relations.flat_map(|it| ["source", "target"].map(|end| it.reference(end)));
    let selected = details.of_type("concept").map(|it| &it.id);
    let ids: BTreeSet<_> = selected.chain(ends.flatten()).collect();
    let concepts = details.concepts.iter().filter(|it| ids.contains(&it.id));
    let (concepts, names): (Vec<_>, Vec<_>) =
        concepts.map(|it| (it.id.to_string(), name(it))).unzip();
    if concepts.is_empty() {
        return false;
    }
    let names = names.join("\n");
    handle(nesso, Event::Copy(Copied { concepts, names }), tx);
    true
}

/// False without an open project.
pub fn paste(nesso: &mut Nesso, tx: &mut Tx) -> bool {
    let Some(project) = nesso.explorer.open.clone() else {
        return false;
    };
    handle(nesso, Event::Paste(project), tx);
    true
}

/// Adds those that still exist to the open project, and selects them with those already there.
pub fn add(nesso: &mut Nesso, mut concepts: Vec<String>) {
    let Some(document) = nesso.document() else {
        return;
    };
    concepts.retain(|id| document.get(id).is_some());
    let here: BTreeSet<_> = nesso.details.concepts.iter().map(|it| &*it.id).collect();
    let others = concepts.iter().filter(|id| !here.contains(id.as_str()));
    let project = &nesso.explorer.open;
    let join = |id| {
        let params = json!({ "project": project, "concept": id });
        ("project.add-concept", params)
    };
    let commands = others.map(join).collect();
    if !concepts.is_empty() && run_each(nesso, commands) {
        select(nesso, concepts);
    }
}
