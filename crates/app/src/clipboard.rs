//! Copying or cutting concepts, and pasting them in another project: the same ones, because they
//! are shared.

use crate::{
    center,
    details::{linked, run_each, select},
    explorer::name,
    plugins::{self, Handled},
    window::Nesso,
};
use rune::Tx;
use rune::machine::{Attempt, Effects, Seq};
use rune_psychoscript::Data;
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
    /// The project that was open.
    from: Option<String>,
    /// Pasting them also takes them out of it.
    cut: bool,
}

enum Event {
    Copy(Copied),
    /// In this project.
    Paste(String),
    /// The text read, or None if there was nothing to read, and the project open now.
    Read(Attempt, Option<String>, Option<String>),
    /// In this project.
    Pasted(Option<String>),
    /// Forgets what is cut.
    GiveUp,
}

enum Effect {
    Write(String),
    Read(Attempt),
    /// To the open project.
    Paste(Copied),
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
                mut copied,
                attempt,
                project,
            },
            Event::Read(answered, text, open),
        ) if attempt == answered => {
            let effects = match text {
                _ if open != Some(project) => Effects::none(),
                None => Effects::one(Effect::Refuse),
                Some(text) if lines(&text) == lines(&copied.names) => {
                    Effects::one(Effect::Paste(copied.clone()))
                }
                Some(_) => {
                    copied.cut = false;
                    Effects::none()
                }
            };
            (Phase::Copied(copied), effects)
        }
        // They aren't in the other project any more, so a view finds how they look in this one.
        (Phase::Copied(mut copied), Event::Pasted(project)) if copied.cut => {
            (copied.from, copied.cut) = (project, false);
            (Phase::Copied(copied), Effects::none())
        }
        (Phase::Copied(copied) | Phase::Reading { copied, .. }, Event::GiveUp) if copied.cut => {
            (Phase::Empty, Effects::none())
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
            Effect::Paste(copied) => {
                // If it is refused, a cut is still there to try again.
                if add(nesso, copied, tx) {
                    handle(nesso, Event::Pasted(nesso.explorer.open.clone()), tx);
                }
            }
            Effect::Refuse => {
                let why = "The clipboard is empty or can't be read; copy the concepts again";
                nesso.refused = Some(why.into());
            }
        }
    }
}

/// Copies the selected concepts, and those of the selected relations. False if there are none.
pub fn copy(nesso: &mut Nesso, tx: &mut Tx) -> bool {
    let relations = nesso.details.selected_relations();
    let ends = relations.flat_map(|it| ["source", "target"].map(|end| it.reference(end)));
    let ends = ends.flatten().map(|id| id.to_string()).collect();
    hold(nesso, ends, false, tx)
}

/// Copies the selected concepts, to take them out of the open project when they are pasted. False
/// if there are none, or no project is open.
pub fn cut(nesso: &mut Nesso, tx: &mut Tx) -> bool {
    nesso.explorer.open.is_some() && hold(nesso, BTreeSet::new(), true, tx)
}

/// The selected concepts and these others.
fn hold(nesso: &mut Nesso, mut ids: BTreeSet<String>, cut: bool, tx: &mut Tx) -> bool {
    let details = &nesso.details;
    ids.extend(details.of_type("concept").map(|it| it.id.to_string()));
    let concepts = details.concepts.iter().filter(|it| ids.contains(&*it.id));
    let (concepts, names): (Vec<_>, Vec<_>) =
        concepts.map(|it| (it.id.to_string(), name(it))).unzip();
    if concepts.is_empty() {
        return false;
    }
    let copied = Copied {
        concepts,
        names: names.join("\n"),
        from: nesso.explorer.open.clone(),
        cut,
    };
    handle(nesso, Event::Copy(copied), tx);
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

/// The concepts of the open project that are cut.
pub fn cut_here(nesso: &Nesso) -> Vec<String> {
    let cut = nesso.clipboard.cut();
    let Some(cut) = cut.filter(|it| it.from == nesso.explorer.open) else {
        return Vec::new();
    };
    let here = nesso.details.concepts.iter().map(|it| it.id.to_string());
    here.filter(|id| cut.concepts.contains(id)).collect()
}

/// For Esc. False if nothing is cut, or if it was in another project and here there is a selection
/// to clear first: nothing shows the cut there, so Esc would seem to do nothing.
pub fn give_up(nesso: &mut Nesso, tx: &mut Tx) -> bool {
    let is_selected = !nesso.details.selected.is_empty();
    let cut = nesso.clipboard.cut();
    if cut.is_none_or(|it| is_selected && it.from != nesso.explorer.open) {
        return false;
    }
    handle(nesso, Event::GiveUp, tx);
    true
}

impl Clipboard {
    fn cut(&self) -> Option<&Copied> {
        match &self.phase {
            Phase::Copied(copied) | Phase::Reading { copied, .. } if copied.cut => Some(copied),
            _ => None,
        }
    }
}

/// Adds those that still exist to the open project, and selects them with those already there. The
/// view does it, if it wants to. False if it was refused.
fn add(nesso: &mut Nesso, copied: Copied, tx: &mut Tx) -> bool {
    let Copied {
        mut concepts,
        from,
        cut,
        ..
    } = copied;
    let Some(document) = nesso.document() else {
        return false;
    };
    concepts.retain(|id| document.get(id).is_some());
    let from = from.filter(|id| document.get(id).is_some());
    let project = &nesso.explorer.open;
    let cut = cut && from != *project;
    if concepts.is_empty() {
        return true;
    }
    let view = center::shown(nesso);
    if let Some(view) = view.filter(|view| nesso.plugins.is_stopped(&view.id)) {
        // It can't say how it pastes, and after a cut what it kept about them would be lost.
        let why = format!("{} has stopped; try it again, then paste", view.label);
        nesso.refused = Some(why);
        return false;
    }
    if let Some(on_paste) = plugins::handler(nesso, Handled::Paste) {
        let concepts = concepts.into_iter().map(Data::String).collect();
        let fields = vec![
            ("concepts", Data::List(concepts)),
            ("from", from.map_or(Data::Nil, Data::String)),
            ("cut", Data::Bool(cut)),
        ];
        nesso.refused = None;
        on_paste.run(nesso, tx, fields);
        return nesso.refused.is_none();
    }
    let run = |command, project, id: &str| {
        let params = json!({ "project": project, "concept": id });
        (command, params)
    };
    let here: BTreeSet<_> = nesso.details.concepts.iter().map(|it| &*it.id).collect();
    let others = concepts.iter().filter(|id| !here.contains(id.as_str()));
    let join = others.map(|id| run("project.add-concept", project, id));
    let there = linked(
        document,
        "project",
        from.as_deref().filter(|_| cut),
        "concept",
    );
    let there = there
        .iter()
        .filter(|it| concepts.contains(&it.id.to_string()));
    let leave = there.map(|it| run("project.remove-concept", &from, &it.id));
    let commands = join.chain(leave).collect();
    let done = run_each(nesso, commands);
    if done {
        select(nesso, concepts);
    }
    done
}
