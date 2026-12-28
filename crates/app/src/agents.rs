//! What the person lets each agent do: the window asks when one has no permission yet, or can only
//! read and wants to edit, and the settings change it.

use crate::{
    folders,
    messages::{About, explain},
    window::{self, Nesso},
};
pub use nesso_host::cli::link::Link;
use nesso_host::{
    Error,
    cli::{AboutFolder, Access, Screen, Waiting, agents, allow, link},
};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::select::SelectState;
use nesso_ui::components::toast::{Toast, Tone, toast};
use nesso_ui::{Theme, t};
use rune::Tx;
use rune::machine::{Attempt, Effects, Seq};
use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a command waits for the person. The agents that run it often give up not much later.
const PATIENCE: Duration = Duration::from_secs(60);

/// For how many seconds after an answer another doesn't count. The next request takes the place of
/// the one answered, so the second click of a double click would answer it unread.
const PAUSE: f64 = 0.5;

/// `C` is a command that waits for the answer, which is an `A`.
#[derive(Debug, Default, PartialEq)]
pub enum Phase<C, A = Access> {
    #[default]
    Quiet,
    /// The person sees it, also once nothing waits any more: the answer counts from the next try.
    Asked(Vec<(Attempt, C)>),
    /// What the person chose, or None to forget the agent, is being written on disk.
    Saving(Option<A>, Vec<(Attempt, C)>),
    /// As long as the window is open.
    Refused,
}

#[derive(Debug)]
pub enum Event<C, A = Access> {
    Ask(Attempt, C),
    /// The command has waited enough.
    GiveUp(Attempt),
    /// What the agent can do from now on, or None to refuse it.
    Answer(Option<A>),
    /// In the settings, or None to be asked again.
    Choose(Option<A>),
    /// What was written, and whether it is on disk.
    Saved(Option<A>, bool),
}

#[derive(Debug, PartialEq)]
pub enum Effect<C, A = Access> {
    Save(Option<A>),
    Run(C, A),
    Refuse(C),
    /// The person hasn't answered yet.
    Late(C),
    /// What the person chose can't be written.
    Unsaved(C),
}

pub fn step<C, A: Clone + PartialEq>(
    phase: &mut Phase<C, A>,
    event: Event<C, A>,
) -> Effects<Effect<C, A>> {
    let all = |waiting: Vec<(Attempt, C)>, effect: &dyn Fn(C) -> Effect<C, A>| {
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
        (Phase::Asked(waiting), Event::Answer(access @ Some(_)) | Event::Choose(access)) => (
            Phase::Saving(access.clone(), waiting),
            Effects::one(Effect::Save(access)),
        ),
        (Phase::Quiet | Phase::Refused, Event::Choose(access)) => (
            Phase::Saving(access.clone(), Vec::new()),
            Effects::one(Effect::Save(access)),
        ),
        // One at a time, or the first could be written last.
        (Phase::Saving(_, waiting), Event::Choose(access)) => {
            (Phase::Saving(access, waiting), Effects::none())
        }
        (Phase::Saving(access, waiting), Event::Saved(saved, _)) if saved != access => (
            Phase::Saving(access.clone(), waiting),
            Effects::one(Effect::Save(access)),
        ),
        (Phase::Asked(waiting), Event::Answer(None)) => {
            (Phase::Refused, all(waiting, &Effect::Refuse))
        }
        (Phase::Saving(Some(access), waiting), Event::Saved(_, true)) => (
            Phase::Quiet,
            all(waiting, &|it| Effect::Run(it, access.clone())),
        ),
        // Forgotten, but it still wants something. Their minute can have ended meanwhile.
        (Phase::Saving(None, waiting), Event::Saved(_, true)) if !waiting.is_empty() => {
            (Phase::Asked(Vec::new()), all(waiting, &Effect::Late))
        }
        // The next try asks again only if what is on disk isn't enough for it.
        (Phase::Saving(_, waiting), Event::Saved(..)) => {
            (Phase::Quiet, all(waiting, &Effect::Unsaved))
        }
        (phase, _) => (phase, Effects::none()),
    };
    *phase = next;
    effects
}

impl<C, A> Phase<C, A> {
    pub fn drop_waiting(&mut self) {
        if let Self::Asked(waiting) | Self::Saving(_, waiting) = self {
            waiting.clear();
        }
    }
}

#[derive(Default)]
pub struct Agents {
    /// By agent, in the order they came. The person sees one at a time.
    pub requests: Vec<(String, Phase<Waiting>)>,
    /// Those that can already read: their request is to edit too.
    pub reads: BTreeSet<String>,
    attempts: Seq,
    /// [`PATIENCE`], except in tests.
    pub patience: Option<Duration>,
    /// When the person last answered, whichever the agent.
    answered: Option<f64>,
    /// What the page of the settings says.
    pub shown: Option<Shown>,
    /// The last time it was read. Only that answer counts, or an older one could replace it.
    reading: Option<Attempt>,
    /// The list of the permissions of each agent.
    pub menus: BTreeMap<String, SelectState>,
    /// The `nesso` command is coming or going, which can wait for a password.
    pub linking: bool,
}

/// As on disk.
pub struct Shown {
    /// The folder of the `nesso` command and what is there, where Nesso makes one.
    pub link: Option<(PathBuf, Result<Link, Error>)>,
    pub agents: Result<BTreeMap<String, Option<Access>>, Error>,
}

impl Shown {
    pub fn read(folder: &Path) -> Self {
        let link = command_folder(folder).map(|bin| {
            #[cfg(windows)]
            let status = link::windows::read(&bin);
            #[cfg(not(windows))]
            let status = link::program().and_then(|program| link::read(&bin, &program));
            (bin, status)
        });
        let agents = agents(folder);
        Self { link, agents }
    }
}

fn command_folder(data: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        // A scene must not offer to change the user's terminal.
        let _ = data;
        std::env::current_exe()
            .ok()
            .and_then(|exe| crate::updates::windows::owned_install(&exe))
    }
    #[cfg(not(windows))]
    link::folder(data)
}

/// Reads again what the settings show, if they are open.
pub fn show(nesso: &mut Nesso) {
    if nesso.settings.page.is_none() {
        return;
    }
    let attempt = nesso.agents.attempts.next();
    nesso.agents.reading = Some(attempt);
    let folder = nesso.data_folder();
    let read = move || (attempt, Shown::read(&folder));
    nesso.work("read agents", read, |nesso, (attempt, shown), _| {
        if nesso.agents.reading == Some(attempt) {
            nesso.agents.shown = Some(shown);
        }
    });
}

/// Installs the `nesso` command, or removes it.
pub fn change_link(nesso: &mut Nesso, install: bool) {
    if !nesso
        .agents
        .shown
        .as_ref()
        .is_some_and(|shown| shown.link.is_some())
    {
        return;
    }
    if mem::replace(&mut nesso.agents.linking, true) {
        return;
    }
    nesso.refused = None;
    let data = nesso.data_folder();
    let change = move || {
        let Some(folder) = command_folder(&data) else {
            return Ok(());
        };
        #[cfg(windows)]
        return link::windows::change(&folder, install);
        #[cfg(not(windows))]
        link::change(&folder, &link::program()?, install)
    };
    nesso.work("nesso command", change, |nesso, changed, _| {
        nesso.agents.linking = false;
        if let Err(error) = changed {
            nesso.refused = Some(explain(&error, About::Document));
        }
        show(nesso);
    });
}

/// Does what an agent asks with this permission, or first asks the person for more.
pub fn run(nesso: &mut Nesso, command: Waiting, access: Option<Access>, tx: &mut Tx) {
    let Some(command) = run_with(nesso, command, access, tx) else {
        return;
    };
    let agent = command.agent().to_owned();
    if access == Some(Access::Read) {
        nesso.agents.reads.insert(agent.clone());
    } else {
        nesso.agents.reads.remove(&agent);
    }
    let late = agent.clone();
    let attempt = attempt(nesso, move |nesso, attempt, tx| {
        on_event(nesso, &late, Event::GiveUp(attempt), tx);
    });
    on_event(nesso, &agent, Event::Ask(attempt, command), tx);
}

/// Gives the command back if this permission isn't enough.
fn run_with(
    nesso: &mut Nesso,
    command: Waiting,
    access: Option<Access>,
    tx: &mut Tx,
) -> Option<Waiting> {
    // While the document closes, the command is dropped, so its terminal knows that nothing was done.
    let window::Phase::Open(storage) = &mut nesso.phase else {
        return None;
    };
    let agent = command.agent();
    // What it read on disk can be the permission the person has just taken away.
    let mut requests = nesso.agents.requests.iter();
    let saving = requests.any(|(it, phase)| it == agent && matches!(phase, Phase::Saving(..)));
    let access = access.filter(|_| !saving);
    match command.about_folder(access, &nesso.plugins) {
        Some(AboutFolder::Load(plugin)) => {
            folders::load(nesso, command, plugin, tx);
            return None;
        }
        Some(AboutFolder::Stop(id)) => {
            folders::stop(nesso, command, &id);
            return None;
        }
        None => {}
    }
    // Shared, because a command of theirs changes the rest of the window.
    let plugins = nesso.plugins.clone();
    let screen = Screen {
        project: nesso.explorer.open.as_deref(),
        selected: &nesso.details.selected,
    };
    let changed = match command.run(access, &screen, &plugins, storage) {
        Ok(changed) => changed,
        Err(command) => return Some(command),
    };
    if changed {
        // Its "Undo" would now undo this change.
        nesso.done = None;
        nesso.show_changes();
    }
    None
}

/// The one of a command that starts to wait for the person, with what to do once it has waited enough.
pub fn attempt(
    nesso: &mut Nesso,
    give_up: impl FnOnce(&mut Nesso, Attempt, &mut Tx) + Send + 'static,
) -> Attempt {
    let attempt = nesso.agents.attempts.next();
    let patience = nesso.agents.patience.unwrap_or(PATIENCE);
    let handle = nesso.handle.clone();
    let give_up = move || handle.update(move |nesso, tx| give_up(nesso, attempt, tx));
    rune::task::spawn_after("agent", patience, give_up).expect("the system has a thread to give");
    attempt
}

/// Drops the commands that wait for the person, as while the document closes: another document is
/// going to take its place.
pub fn drop_waiting(nesso: &mut Nesso) {
    for (_, phase) in &mut nesso.agents.requests {
        phase.drop_waiting();
    }
    for (_, phase) in &mut nesso.folders.requests {
        phase.drop_waiting();
    }
}

pub fn on_event(nesso: &mut Nesso, agent: &str, event: Event<Waiting>, tx: &mut Tx) {
    if matches!(event, Event::Saved(None, true)) {
        nesso.agents.reads.remove(agent);
    }
    let reads = nesso.agents.reads.contains(agent);
    let requests = &mut nesso.agents.requests;
    let known = requests.iter().position(|(it, _)| it == agent);
    let at = known.unwrap_or_else(|| {
        requests.push((agent.into(), Phase::Quiet));
        requests.len() - 1
    });
    for effect in step(&mut requests[at].1, event) {
        match effect {
            Effect::Save(access) => save(nesso, agent.into(), access),
            Effect::Run(command, access) => {
                // The person has just chosen that it only reads, so this doesn't ask for more.
                if let Some(command) = run_with(nesso, command, Some(access), tx) {
                    command.read_only();
                }
            }
            Effect::Refuse(command) => command.refused(reads),
            Effect::Late(command) => command.late(reads),
            Effect::Unsaved(command) => command.unsaved(),
        }
    }
}

fn save(nesso: &Nesso, agent: String, access: Option<Access>) {
    let folder = nesso.data_folder();
    let save = move || {
        let saved = allow(&folder, &agent, access);
        (agent, access, saved)
    };
    nesso.work("allow agent", save, |nesso, (agent, access, saved), tx| {
        let done = saved.is_ok();
        if let Err(error) = saved {
            nesso.refused = Some(explain(&error, About::Document));
        }
        on_event(nesso, &agent, Event::Saved(access, done), tx);
        show(nesso);
    });
}

/// The first request without an answer.
pub fn request(nesso: &Nesso, theme: &'static Theme) -> Option<Toast> {
    let mut requests = nesso.agents.requests.iter();
    let (agent, _) = requests.find(|(_, phase)| matches!(phase, Phase::Asked(_)))?;
    let (key, title, text, answers) = if nesso.agents.reads.contains(agent) {
        let answers = vec![
            (t!("agent.refuse"), None),
            (t!("agent.allow"), Some(Access::Edit)),
        ];
        let title = t!("agent.title-edit", agent = agent);
        ("agent-edit", title, t!("agent.text-edit"), answers)
    } else {
        let answers = vec![
            (t!("agent.refuse"), None),
            (t!("agent.read"), Some(Access::Read)),
            (t!("agent.edit"), Some(Access::Edit)),
        ];
        let title = t!("agent.title", agent = agent);
        ("agent", title, t!("agent.text"), answers)
    };
    let answers = answers.into_iter().map(|(label, access)| {
        let agent = agent.clone();
        answer(label, move |nesso, tx| {
            on_event(nesso, &agent, Event::Answer(access), tx);
        })
    });
    // By agent, so that a press meant for one never answers the next.
    let key = format!("{key}-{agent}");
    let tone = Tone::Question;
    Some(toast(theme, &key, tone, &title, Some(text), answers))
}

/// The button for an answer to a request.
pub fn answer(label: &str, answer: impl Fn(&mut Nesso, &mut Tx) + 'static) -> Button {
    let button = Button::new(label).variant(ButtonVariant::Outline);
    button.on_press(move |nesso: &mut Nesso, tx: &mut Tx| {
        let (now, last) = (tx.clock(), &mut nesso.agents.answered);
        if last.is_some_and(|last| now - last < PAUSE) {
            return;
        }
        *last = Some(now);
        answer(nesso, tx);
    })
}
