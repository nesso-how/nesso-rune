//! What the window asks the person when an agent has no permission yet.

use crate::{
    details,
    messages::{About, explain},
    window::{self, Nesso},
};
use nesso_host::cli::{Access, Waiting, allow};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::toast::{Toast, Tone, toast};
use nesso_ui::{Theme, t};
use rune::Tx;
use rune::machine::{Attempt, Effects, Seq};
use std::{mem, time::Duration};

/// How long a command waits for the person. The agents that run it often give up not much later.
const PATIENCE: Duration = Duration::from_secs(60);

/// For how many seconds after an answer another doesn't count. The next request takes the place of
/// the one answered, so the second click of a double click would answer it unread.
const PAUSE: f64 = 0.5;

/// `C` is a command that waits for the answer.
#[derive(Debug, Default, PartialEq)]
pub enum Phase<C> {
    #[default]
    Quiet,
    /// The person sees it, also once nothing waits any more: the answer counts from the next try.
    Asked(Vec<(Attempt, C)>),
    /// The answer is being written on disk.
    Saving(Access, Vec<(Attempt, C)>),
    /// As long as the window is open.
    Refused,
}

#[derive(Debug)]
pub enum Event<C> {
    Ask(Attempt, C),
    /// The command has waited enough.
    GiveUp(Attempt),
    /// What the agent can do from now on, or None to refuse it.
    Answer(Option<Access>),
    /// Whether the answer is on disk.
    Saved(bool),
}

#[derive(Debug, PartialEq)]
pub enum Effect<C> {
    Save(Access),
    Run(C, Access),
    Refuse(C),
    /// The person hasn't answered yet.
    Late(C),
}

pub fn step<C>(phase: &mut Phase<C>, event: Event<C>) -> Effects<Effect<C>> {
    let all = |waiting: Vec<(Attempt, C)>, effect: &dyn Fn(C) -> Effect<C>| {
        Effects::Many(waiting.into_iter().map(|(_, it)| effect(it)).collect())
    };
    let (next, effects) = match (mem::take(phase), event) {
        (Phase::Quiet, Event::Ask(attempt, command)) => {
            (Phase::Asked(vec![(attempt, command)]), Effects::none())
        }
        (Phase::Asked(mut waiting), Event::Ask(attempt, command)) => {
            waiting.push((attempt, command));
            (Phase::Asked(waiting), Effects::none())
        }
        (Phase::Saving(access, mut waiting), Event::Ask(attempt, command)) => {
            waiting.push((attempt, command));
            (Phase::Saving(access, waiting), Effects::none())
        }
        (Phase::Refused, Event::Ask(_, command)) => {
            (Phase::Refused, Effects::one(Effect::Refuse(command)))
        }
        (Phase::Asked(mut waiting), Event::GiveUp(attempt)) => {
            let late = waiting.extract_if(.., |(it, _)| *it == attempt).collect();
            (Phase::Asked(waiting), all(late, &Effect::Late))
        }
        (Phase::Asked(waiting), Event::Answer(Some(access))) => (
            Phase::Saving(access, waiting),
            Effects::one(Effect::Save(access)),
        ),
        (Phase::Asked(waiting), Event::Answer(None)) => {
            (Phase::Refused, all(waiting, &Effect::Refuse))
        }
        (Phase::Saving(access, waiting), Event::Saved(true)) => {
            (Phase::Quiet, all(waiting, &|it| Effect::Run(it, access)))
        }
        // Their minute can have ended while it was being written.
        (Phase::Saving(_, waiting), Event::Saved(false)) => {
            (Phase::Asked(Vec::new()), all(waiting, &Effect::Late))
        }
        (phase, _) => (phase, Effects::none()),
    };
    *phase = next;
    effects
}

#[derive(Default)]
pub struct Agents {
    /// By agent, in the order they came. The person sees one at a time.
    pub requests: Vec<(String, Phase<Waiting>)>,
    attempts: Seq,
    /// When the person last answered, whichever the agent.
    answered: Option<f64>,
}

/// Does what an agent asks with this permission, or first asks the person for one.
pub fn run(nesso: &mut Nesso, command: Waiting, access: Option<Access>, tx: &mut Tx) {
    // While the document closes, the command is dropped, so its terminal knows that nothing was done.
    let window::Phase::Open(storage) = &mut nesso.phase else {
        return;
    };
    let agent = command.agent().to_owned();
    // Shared, because a command of theirs changes the rest of the window.
    let plugins = nesso.plugins.clone();
    match command.run(access, &plugins, storage) {
        Ok(false) => {}
        Ok(true) => {
            // Its "Undo" would now undo this change.
            nesso.done = None;
            details::show_changes(nesso);
        }
        Err(command) => {
            let attempt = nesso.agents.attempts.next();
            let (handle, late) = (nesso.handle.clone(), agent.clone());
            let give_up = move || {
                handle.update(move |nesso, tx| on_event(nesso, &late, Event::GiveUp(attempt), tx));
            };
            rune::task::spawn_after("agent", PATIENCE, give_up)
                .expect("the system has a thread to give");
            on_event(nesso, &agent, Event::Ask(attempt, command), tx);
        }
    }
}

/// Drops the commands that wait for the person, as while the document closes: another document is
/// going to take its place.
pub fn drop_waiting(nesso: &mut Nesso) {
    for (_, phase) in &mut nesso.agents.requests {
        if let Phase::Asked(waiting) | Phase::Saving(_, waiting) = phase {
            waiting.clear();
        }
    }
}

fn on_event(nesso: &mut Nesso, agent: &str, event: Event<Waiting>, tx: &mut Tx) {
    let requests = &mut nesso.agents.requests;
    let known = requests.iter().position(|(it, _)| it == agent);
    let at = known.unwrap_or_else(|| {
        requests.push((agent.into(), Phase::Quiet));
        requests.len() - 1
    });
    for effect in step(&mut requests[at].1, event) {
        match effect {
            Effect::Save(access) => save(nesso, agent.into(), access),
            Effect::Run(command, access) => run(nesso, command, Some(access), tx),
            Effect::Refuse(command) => command.refused(),
            Effect::Late(command) => command.late(),
        }
    }
}

fn save(nesso: &Nesso, agent: String, access: Access) {
    let folder = nesso.data_folder();
    let save = move || {
        let saved = allow(&folder, &agent, access);
        (agent, saved)
    };
    nesso.work("allow agent", save, |nesso, (agent, saved), tx| {
        let done = saved.is_ok();
        if let Err(error) = saved {
            nesso.refused = Some(explain(&error, About::Document));
        }
        on_event(nesso, &agent, Event::Saved(done), tx);
    });
}

/// The first request without an answer.
pub fn request(nesso: &Nesso, theme: &'static Theme) -> Option<Toast> {
    let mut requests = nesso.agents.requests.iter();
    let (agent, _) = requests.find(|(_, phase)| matches!(phase, Phase::Asked(_)))?;
    let answers = [
        (t!("agent.refuse"), None),
        (t!("agent.read"), Some(Access::Read)),
        (t!("agent.edit"), Some(Access::Edit)),
    ];
    let answers = answers.map(|(label, access)| {
        let agent = agent.clone();
        let button = Button::new(label).variant(ButtonVariant::Outline);
        button.on_press(move |nesso: &mut Nesso, tx: &mut Tx| {
            let (now, last) = (tx.clock(), &mut nesso.agents.answered);
            if last.is_some_and(|last| now - last < PAUSE) {
                return;
            }
            *last = Some(now);
            on_event(nesso, &agent, Event::Answer(access), tx);
        })
    });
    // By agent, so that a press meant for one never answers the next.
    let key = format!("agent-{agent}");
    let title = t!("agent.title", agent = agent);
    let text = Some(t!("agent.text"));
    Some(toast(theme, &key, Tone::Question, &title, text, answers))
}
