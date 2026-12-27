//! The shared folder in the settings, and what the window does with arrivals.

use crate::{
    backups::in_home,
    details, explorer,
    messages::{About, Question, explain},
    window::{Nesso, Phase as Document, now},
};
use nesso_core::{Computer, Id};
use nesso_host::{
    Error,
    storage::{Choice, Delay, Linked, Status, Storage, Trouble},
};
use nesso_ui::{
    Theme,
    components::{
        button::{Button, ButtonVariant},
        settings::{heading, rows, setting, setting_with},
        toast::{Toast, Tone, toast},
    },
    language::{list, recent},
    plural, t,
};
use rune::{
    El, FileDialogOptions, Tx, col, el,
    machine::{Attempt, Seq},
    text,
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    mem,
    path::{Path, PathBuf},
};

pub const FOLDER: &str = "sync-folder";
pub const RESOLVE: &str = "sync-resolve";
pub const CLOCK: &str = "sync-clock";

#[derive(Default)]
pub struct Sync {
    phase: Phase,
    attempts: Seq,
    watching: Option<Attempt>,
    pub status: Status,
    receiving: Receive,
    edits: [(u64, Option<String>); 3],
    writing_until: Option<f64>,
    returned: BTreeMap<Id, Computer>,
    pub notices: VecDeque<(String, String)>,
    problem: Problem,
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Choosing(Attempt),
}

pub enum Work {
    Link(PathBuf, Option<Choice>),
    Unlink,
    WriteAgain,
    Remove(Computer),
}

pub type Result = std::result::Result<Option<(PathBuf, Vec<String>)>, Error>;

impl Work {
    pub fn run(self, storage: &mut Storage) -> Result {
        match self {
            Self::Link(path, choice) => storage
                .link(&path, choice)
                .map(|it| it.map(|names| (path, names))),
            Self::Unlink => storage.unlink().map(|()| None),
            Self::WriteAgain => storage.write_again().map(|()| None),
            Self::Remove(computer) => storage.remove_computer(&computer).map(|()| None),
        }
    }
}

enum Event {
    Choose,
    Chosen(Attempt, std::result::Result<Option<PathBuf>, String>),
}

enum Effect {
    Ask(Attempt),
    Link(PathBuf),
    Refuse(String),
}

fn step(phase: &mut Phase, attempts: &mut Seq, event: Event) -> Option<Effect> {
    match (&*phase, event) {
        (Phase::Idle, Event::Choose) => {
            let attempt = attempts.next();
            *phase = Phase::Choosing(attempt);
            Some(Effect::Ask(attempt))
        }
        (Phase::Choosing(attempt), Event::Chosen(answered, path)) if *attempt == answered => {
            *phase = Phase::Idle;
            match path {
                Ok(path) => path.map(Effect::Link),
                Err(reason) => Some(Effect::Refuse(t!("error.no-file-chooser", reason = reason))),
            }
        }
        _ => None,
    }
}

fn handle(nesso: &mut Nesso, event: Event, tx: &mut Tx) {
    let sync = &mut nesso.sync;
    match step(&mut sync.phase, &mut sync.attempts, event) {
        Some(Effect::Ask(attempt)) => {
            nesso.refused = None;
            let options = FileDialogOptions {
                directory: folder(nesso).map(Path::to_owned),
                ..FileDialogOptions::new()
            };
            tx.open_folder(options, move |nesso, path, tx| {
                let path = path.map_err(|error| error.to_string());
                handle(nesso, Event::Chosen(attempt, path), tx);
            });
        }
        Some(Effect::Link(path)) => work(nesso, Work::Link(path, None), tx),
        Some(Effect::Refuse(why)) => nesso.refused = Some(why),
        None => {}
    }
}

pub fn work(nesso: &mut Nesso, work: Work, tx: &mut Tx) {
    if matches!(nesso.sync.phase, Phase::Idle)
        && matches!(nesso.phase, Document::Open(_))
        && details::finish_edit(nesso)
        && explorer::finish_rename(nesso)
    {
        nesso.sync(work, tx);
    }
}

pub fn complete(nesso: &mut Nesso, done: Result, tx: &mut Tx) {
    match done {
        Ok(Some((path, names))) => nesso.question = Some(Question::SyncReplace { path, names }),
        Ok(None) => {}
        Err(error) => nesso.refused = Some(explain(&error, About::Sync)),
    }
    nesso.sync.receiving = Receive::Ready;
    tx.wake_at(tx.clock());
}

pub fn folder(nesso: &Nesso) -> Option<&Path> {
    let path = &nesso.sync.status.folder;
    (!path.as_os_str().is_empty()).then_some(path)
}

pub fn watch(nesso: &mut Nesso) {
    let Document::Open(storage) = &mut nesso.phase else {
        return;
    };
    let sync = &mut nesso.sync;
    let attempt = sync.attempts.next();
    sync.watching = Some(attempt);
    let handle = nesso.handle.clone();
    storage.watch(move |status| {
        let status = status.clone();
        handle.update(move |nesso, tx| {
            if nesso.sync.watching == Some(attempt) {
                update(nesso, status, tx);
            }
        });
    });
}

#[derive(Default)]
enum Problem {
    #[default]
    None,
    Pending(f64),
    Shown,
    Dismissed,
}

impl Problem {
    fn observed(&mut self, trouble: bool, changed: bool, now: f64) {
        // Wait for another check: reconnecting a disk in the meantime needs no warning.
        *self = match (mem::take(self), trouble, changed) {
            (_, false, _) => Self::None,
            (Self::None, true, _) | (_, true, true) => Self::Pending(now),
            (Self::Pending(since), true, false) if now - since >= 2.0 => Self::Shown,
            (phase, true, false) => phase,
        };
    }
}

/// Between parts the next frame can go on. Between files the exchange thread says when it is ready.
#[derive(Default)]
enum Receive {
    #[default]
    Idle,
    Ready,
    Waiting,
}

fn update(nesso: &mut Nesso, status: Status, tx: &mut Tx) {
    let sync = &mut nesso.sync;
    if status.folder != sync.status.folder {
        sync.problem = Problem::None;
    }
    if status.checked != sync.status.checked {
        sync.problem.observed(
            status.trouble.is_some(),
            status.trouble != sync.status.trouble,
            tx.clock(),
        );
    }
    if status.arrived || sync.status.arrived {
        sync.receiving = Receive::Ready;
        tx.wake_at(tx.clock());
    }
    sync.status = status;
}

pub fn poll(nesso: &mut Nesso, tx: &mut Tx) -> bool {
    if !matches!(nesso.phase, Document::Open(_)) {
        return false;
    }
    let [name, note] = nesso.details.editors();
    let renaming = nesso.explorer.editor();
    let editors = [Some(name), Some(note), renaming];
    for (editor, (known_revision, known_preedit)) in editors.into_iter().zip(&mut nesso.sync.edits)
    {
        let revision = editor.map_or(0, |it| it.content_revision());
        let preedit = editor.and_then(|it| it.preedit()).map(|(text, _)| text);
        if revision != 0 && revision != *known_revision
            || preedit.is_some() && preedit != known_preedit.as_deref()
        {
            nesso.sync.writing_until = Some(tx.clock() + 30.0);
        }
        *known_revision = revision;
        if preedit != known_preedit.as_deref() {
            *known_preedit = preedit.map(str::to_owned);
        }
    }
    match nesso.sync.receiving {
        Receive::Idle => return returned(nesso),
        Receive::Waiting => return false,
        Receive::Ready => {}
    }
    let writing = nesso.sync.writing_until;
    if let Some(until) = writing {
        if tx.clock() < until && (tx.text_focused() || renaming.is_some()) {
            tx.wake_at(until);
            return false;
        }
        let refused = nesso.refused.clone();
        if !details::finish_edit(nesso) || !explorer::finish_rename(nesso) {
            return nesso.refused != refused;
        }
        nesso.sync.writing_until = None;
    }
    let Document::Open(storage) = &mut nesso.phase else {
        return false;
    };
    let before = storage.changes();
    let Some(part) = storage.receive() else {
        if nesso.sync.status.arrived {
            nesso.sync.receiving = Receive::Waiting;
            return writing.is_some();
        }
        nesso.sync.receiving = Receive::Idle;
        return returned(nesso) || writing.is_some();
    };
    nesso.sync.returned.extend(part);
    tx.wake_at(tx.clock());
    if storage.changes() != before {
        nesso.done = None;
        nesso.show_changes();
    }
    true
}

fn returned(nesso: &mut Nesso) -> bool {
    if nesso.sync.returned.is_empty() {
        return false;
    }
    let ids = mem::take(&mut nesso.sync.returned);
    let Some(document) = nesso.document() else {
        return false;
    };
    let mut records: Vec<_> = ids
        .iter()
        .filter_map(|(id, who)| Some((document.get(id)?, who)))
        .collect();
    if records.is_empty() {
        return false;
    }
    let concept = |record: &nesso_core::Record| *record.type_name == *"concept";
    let title = if records.iter().any(|(record, _)| concept(record)) {
        records.retain(|(record, _)| concept(record));
        match &records[..] {
            [(record, _)] if let Some(name) = record.text("name").filter(|it| !it.is_empty()) => {
                t!("sync.returned-name", name = name)
            }
            _ => plural!("sync.returned-concepts", records.len()),
        }
    } else {
        plural!("sync.returned-records", records.len())
    };
    let computers = &nesso.sync.status.computers;
    let names: BTreeSet<_> = records
        .iter()
        .filter_map(|(_, who)| {
            let computer = computers.iter().find(|it| &it.id == *who)?;
            (!computer.name.is_empty()).then(|| computer.name.clone())
        })
        .collect();
    let one = records.len() == 1;
    let where_changed = if names.is_empty() {
        if one {
            t!("sync.returned-elsewhere-one")
        } else {
            t!("sync.returned-elsewhere-many")
        }
        .into()
    } else {
        list(&Vec::from_iter(names))
    };
    let text = if one {
        t!("sync.returned-why", computers = where_changed)
    } else {
        t!("sync.returned-many-why", computers = where_changed)
    };
    nesso.sync.notices.push_back((title, text));
    true
}

pub fn example_returned(nesso: &mut Nesso, id: String) {
    let computer = Linked {
        id: "abcdef012345".into(),
        name: "MacBook Air".into(),
        last: None,
        delay: None,
    };
    nesso.sync.returned.insert(id.into(), computer.id.clone());
    nesso.sync.status.computers.push(computer);
    returned(nesso);
}

pub fn has_notice(nesso: &Nesso) -> bool {
    !nesso.sync.notices.is_empty() || matches!(nesso.sync.problem, Problem::Shown)
}

pub fn notices(nesso: &Nesso, theme: &'static Theme) -> [Option<Toast>; 2] {
    let stopped = match (&nesso.sync.problem, &nesso.sync.status.trouble) {
        (Problem::Shown, Some(trouble)) => {
            let text = if *trouble == Trouble::FolderMissing {
                t!("sync.stopped-missing").to_owned()
            } else {
                let (title, help) = problem(trouble);
                t!("sync.stopped-why", problem = title, help = help)
            };
            Some(
                toast(
                    theme,
                    "sync-stopped",
                    Tone::Warning,
                    t!("sync.stopped"),
                    Some(&text),
                    [],
                )
                .on_close(|nesso: &mut Nesso| nesso.sync.problem = Problem::Dismissed),
            )
        }
        _ => None,
    };
    let returned = nesso.sync.notices.front().map(|(title, text)| {
        toast(theme, "sync-returned", Tone::Info, title, Some(text), []).on_close(
            |nesso: &mut Nesso| {
                nesso.sync.notices.pop_front();
            },
        )
    });
    [stopped, returned]
}

fn problem(trouble: &Trouble) -> (&'static str, String) {
    match trouble {
        Trouble::FolderMissing => (t!("sync.missing"), t!("sync.missing-help").into()),
        Trouble::OtherDocument => (
            t!("sync.other-document"),
            t!("sync.other-document-help").into(),
        ),
        Trouble::ClockAhead => (t!("sync.clock"), t!("sync.clock-help").into()),
        Trouble::Failed(error) => (t!("sync.problem"), explain(error, About::Sync)),
    }
}

fn last_change(last: Option<i64>) -> String {
    last.map_or_else(
        || t!("sync.no-changes").into(),
        |at| t!("sync.last-change", date = recent(at, now())),
    )
}

fn delay(delay: &Delay) -> String {
    match delay {
        Delay::Waiting => t!("sync.waiting-files").into(),
        Delay::NewerNesso => t!("sync.newer").into(),
        Delay::Damaged { reason, .. } => t!("sync.damaged", reason = reason),
        Delay::Clock(at) => t!("sync.computer-clock", date = recent(*at, now())),
        Delay::OtherDocument { .. } => t!("sync.computer-other-document").into(),
    }
}

pub fn computer_name(computer: &Linked) -> String {
    if computer.name.is_empty() {
        t!("sync.unknown-computer", id = computer.id)
    } else {
        computer.name.clone()
    }
}

pub fn remove_key(id: &Computer) -> String {
    format!("sync-remove-{id}")
}

pub fn view(nesso: &Nesso, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let Sync { phase, status, .. } = &nesso.sync;
    let busy = !matches!(phase, Phase::Idle) || !matches!(nesso.phase, Document::Open(_));
    let button = |label| {
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .aria_disabled(busy)
    };
    let line = |words| {
        text(words)
            .font(theme.ty.ui)
            .wrap()
            .color(theme.c.text_base)
    };
    let path = folder(nesso);
    let pick = if path.is_some() {
        t!("sync.change")
    } else {
        t!("sync.choose")
    };
    let choose = button(pick)
        .on_press(|nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Choose, tx))
        .build(theme)
        .key(FOLDER);
    let name = t!("sync.folder");
    let choose = choose.label(format!("{name}: {pick}"));
    let share = match path {
        Some(path) => setting_with(theme, name, &in_home(path), choose),
        None => setting(theme, name, choose),
    }
    .key("sync-share");
    let title = heading(theme, t!("settings.sync"));
    let introduction = col()
        .gap(8.0)
        .children([line(t!("sync.what")), line(t!("sync.privacy"))]);
    let page = col().children([title, introduction]);
    let Some(path) = path else {
        return page.child(rows(theme, [share]));
    };
    let (state, help) = match &status.trouble {
        Some(trouble) => problem(trouble),
        None if status.arrived => (t!("sync.receiving"), t!("sync.receiving-help").into()),
        None if status.sending => (t!("sync.sending"), t!("sync.sending-help").into()),
        None => {
            let help = status.checked.map_or_else(String::new, |at| {
                if now().saturating_sub(at) <= 15_000 {
                    t!("sync.checked-recently").into()
                } else {
                    t!("sync.checked", date = recent(at, now()))
                }
            });
            (t!("sync.up-to-date"), help)
        }
    };
    let control = match status.trouble {
        Some(Trouble::OtherDocument) => {
            let path = path.to_owned();
            button(t!("sync.resolve"))
                .on_press(move |nesso: &mut Nesso, tx: &mut Tx| {
                    work(nesso, Work::Link(path.clone(), None), tx)
                })
                .build(theme)
                .key(RESOLVE)
        }
        Some(Trouble::ClockAhead) => button(t!("sync.clock-action"))
            .on_press(|nesso: &mut Nesso| nesso.question = Some(Question::SyncClock))
            .build(theme)
            .key(CLOCK),
        _ => el(),
    };
    let status_row = setting_with(theme, state, &help, control)
        .key("sync-status")
        .role("status")
        .label(state);
    let here = t!("sync.this-computer");
    let own = setting_with(theme, here, &last_change(status.local_last), el())
        .key("sync-own")
        .role("group")
        .label(here);
    let computers = status.computers.iter().map(|computer| {
        let what = computer
            .delay
            .as_ref()
            .map_or_else(|| last_change(computer.last), delay);
        let name = computer_name(computer);
        let computer = computer.clone();
        let key = remove_key(&computer.id);
        let row_key = format!("computer-{}", computer.id);
        let remove = button(t!("sync.remove"))
            .on_press(move |nesso: &mut Nesso| {
                nesso.question = Some(Question::SyncRemove(computer.clone()));
            })
            .build(theme)
            .key(key)
            .label(format!("{name}: {}", t!("sync.remove")));
        setting_with(theme, &name, &what, remove).key(row_key)
    });
    let send = button(t!("sync.send"))
        .on_press(|nesso: &mut Nesso| {
            if let Document::Open(storage) = &nesso.phase {
                storage.send_everything();
            }
        })
        .build(theme);
    let stop = button(t!("sync.stop"))
        .on_press(|nesso: &mut Nesso, tx: &mut Tx| work(nesso, Work::Unlink, tx))
        .build(theme);
    let actions = [
        setting_with(theme, t!("sync.send-title"), t!("sync.send-help"), send),
        setting_with(theme, t!("sync.stop-title"), t!("sync.stop-help"), stop),
    ];
    let pending = status.waiting.iter().map(|(name, count)| {
        let what = plural!("sync.waiting", *count);
        text(format!("{name}: {what}"))
            .font(theme.ty.small)
            .wrap()
            .color(theme.c.text_muted)
    });
    let rejected = status.rejected.as_ref().map(|reason| {
        text(t!("sync.rejected", reason = reason))
            .font(theme.ty.small)
            .wrap()
            .color(theme.c.text_muted)
    });
    let status_row = col()
        .key("sync-status")
        .child(status_row)
        .children(pending.chain(rejected));
    let top = rows(theme, [status_row, share]).key("sync-folder-rows");
    let computers = rows(theme, [own].into_iter().chain(computers)).key("sync-computers");
    page.children([top, computers, rows(theme, actions).key("sync-actions")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_folder_chooser_can_cancel_or_report_an_error() {
        let mut phase = Phase::Idle;
        let mut attempts = Seq::default();
        for path in [Ok(None), Err("no dialog".into())] {
            let Some(Effect::Ask(attempt)) = step(&mut phase, &mut attempts, Event::Choose) else {
                panic!("the folder chooser opens");
            };
            let stale = Event::Chosen(attempts.next(), path.clone());
            assert!(step(&mut phase, &mut attempts, stale).is_none());
            assert!(matches!(phase, Phase::Choosing(it) if it == attempt));
            let answer = Event::Chosen(attempt, path.clone());
            match path {
                Ok(_) => assert!(step(&mut phase, &mut attempts, answer).is_none()),
                Err(reason) => assert!(matches!(
                    step(&mut phase, &mut attempts, answer),
                    Some(Effect::Refuse(message)) if message.contains(&reason)
                )),
            }
            assert!(matches!(phase, Phase::Idle));
        }
    }
}
