//! What the window says and asks.

use crate::{
    agents,
    backups::{in_home, restore_key},
    details,
    explorer::{self, name},
    folders, news, settings, sync, updates,
    window::{Event, Nesso, NotOpen, Phase, Restored, Start, now},
};
use nesso_core::Id;
use nesso_host::{
    Error, ErrorCode, display_path,
    storage::{Backup, Choice, Linked, Recovery},
};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::checkbox::Checkbox;
use nesso_ui::components::confirmation::confirmation;
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::toast::{self, Toast, ToastTimer, Tone, toast};
use nesso_ui::{
    Theme,
    language::{self, date, recent},
    plural, t,
};
use rune::{El, Tx, row};
use serde_json::json;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// The key of the button that replaces the document with an empty one.
const START: &str = "start-from-empty";

pub enum Question {
    DeleteProject {
        id: String,
        name: String,
        /// How many concepts are in no other project.
        only_here: usize,
        keep: bool,
    },
    DeleteGroup {
        id: String,
        name: String,
    },
    /// Only if some of the selected concepts are in several projects, or are all a project has.
    DeleteSelected {
        /// How many of them are in several projects.
        shared: usize,
        /// The projects left without concepts.
        emptied: Vec<Id>,
        /// Whether to delete those projects too.
        also: bool,
    },
    /// Closing failed, for this reason.
    Unsaved(String),
    /// There is a backup to restore, made at this time.
    StartFromEmpty(String),
    Restore(Backup),
    SyncReplace {
        path: PathBuf,
        names: Vec<String>,
    },
    SyncRemove(Linked),
    SyncClock,
}

pub fn question(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let Some(question) = &nesso.question else {
        return;
    };
    let close = |nesso: &mut Nesso| nesso.question = None;
    // Whether it is on, and what it says.
    let mut choice = None;
    let (mut no, mut yes) = (t!("cancel"), t!("delete"));
    let (title, text) = match question {
        Question::DeleteProject {
            name,
            only_here,
            keep,
            ..
        } => {
            if *only_here > 0 {
                let label = plural!("question.delete-project.keep", *only_here);
                choice = Some((*keep, label));
            }
            (
                t!("question.delete-project.title", name = name),
                t!("question.delete-project.text").into(),
            )
        }
        Question::DeleteGroup { name, .. } => (
            t!("question.delete-group.title", name = name),
            t!("question.delete-group.text").into(),
        ),
        Question::DeleteSelected {
            shared,
            emptied,
            also,
        } => {
            if !emptied.is_empty() {
                choice = Some((*also, plural!("question.also-emptied", emptied.len())));
            }
            let details = &nesso.details;
            if let Some(concept) = details.concept() {
                let text = match shared {
                    0 => t!("question.delete-concept.text").into(),
                    _ => {
                        let projects = details.projects.len();
                        t!("question.delete-concept.shared", projects = projects)
                    }
                };
                let name = name(concept);
                (t!("question.delete-concept.title", name = name), text)
            } else {
                let text = match shared {
                    0 => t!("question.delete-several.text").into(),
                    _ => plural!("question.delete-several.shared", *shared),
                };
                let what = details.count();
                (t!("question.delete-several.title", what = what), text)
            }
        }
        Question::Unsaved(reason) => {
            (no, yes) = (t!("question.unsaved.no"), t!("question.unsaved.yes"));
            (
                t!("question.unsaved.title").into(),
                t!("question.unsaved.text", reason = reason),
            )
        }
        Question::StartFromEmpty(date) => {
            yes = t!("start-from-empty");
            (
                t!("question.start-from-empty.title").into(),
                t!("question.start-from-empty.text", date = date),
            )
        }
        Question::Restore(backup) => {
            yes = t!("restore");
            let date = recent(backup.date, now());
            (
                t!("question.restore.title").into(),
                t!("question.restore.text", date = date),
            )
        }
        Question::SyncReplace { names, .. } => {
            yes = t!("sync.use-folder");
            let names: Vec<_> = names.iter().filter(|it| !it.is_empty()).cloned().collect();
            let text = if names.is_empty() {
                t!("sync.replace-unknown").into()
            } else {
                t!("sync.replace-text", computers = language::list(&names))
            };
            (t!("sync.replace-title").into(), text)
        }
        Question::SyncRemove(computer) => {
            yes = t!("sync.remove");
            let name = sync::computer_name(computer);
            (
                t!("sync.remove-title", computer = name),
                t!("sync.remove-help").into(),
            )
        }
        Question::SyncClock => {
            yes = t!("sync.send");
            (t!("sync.clock").into(), t!("sync.clock-help").into())
        }
    };
    let toggle = |nesso: &mut Nesso| {
        if let Some(
            Question::DeleteProject { keep: on, .. } | Question::DeleteSelected { also: on, .. },
        ) = &mut nesso.question
        {
            *on = !*on;
        }
    };
    let choice = choice.map(|(on, label): (bool, String)| {
        let checkbox = Checkbox::new(on).label(label).wrap();
        checkbox.on_toggle(toggle).build(theme)
    });
    let extra = choice.or_else(|| {
        (matches!(question, Question::Restore(_)) && sync::folder(nesso).is_some()).then(|| {
            rune::text(t!("question.restore.sync"))
                .font(theme.ty.ui)
                .wrap()
                .color(theme.c.text_base)
        })
    });
    let no = Button::new(no)
        .variant(ButtonVariant::Outline)
        .on_press(close)
        .build(theme);
    let yes = Button::new(yes)
        .variant(ButtonVariant::Submit)
        .on_press(confirm)
        .build(theme);
    let add = matches!(question, Question::SyncReplace { .. }).then(|| {
        Button::new(t!("sync.add-mine"))
            .variant(ButtonVariant::Outline)
            .on_press(|nesso: &mut Nesso, tx: &mut Tx| choose_document(nesso, Choice::AddMine, tx))
            .build(theme)
    });
    let dialog = confirmation(
        "question",
        &title,
        &text,
        extra,
        [no].into_iter().chain(add).chain([yes]),
    );
    let dialog = if matches!(question, Question::SyncReplace { .. }) {
        dialog.width(540.0)
    } else {
        dialog
    };
    dialog
        .open(true)
        .focus_return(match question {
            Question::DeleteSelected { .. } => details::MENU.to_owned(),
            Question::StartFromEmpty(_) => START.into(),
            Question::Restore(backup) => restore_key(backup),
            Question::SyncReplace { path, .. } if sync::folder(nesso) == Some(path) => {
                sync::RESOLVE.into()
            }
            Question::SyncReplace { .. } => sync::FOLDER.into(),
            Question::SyncRemove(computer) => sync::remove_key(&computer.id),
            Question::SyncClock => sync::CLOCK.into(),
            _ => explorer::KEY.into(),
        })
        .on_close(close)
        .build(theme, overlays);
}

fn confirm(nesso: &mut Nesso, tx: &mut Tx) {
    match nesso.question.take() {
        Some(Question::DeleteProject { id, keep, .. }) => {
            nesso.run(
                "project.delete",
                json!({ "id": id, "delete-orphans": !keep }),
            );
        }
        Some(Question::DeleteGroup { id, .. }) => {
            nesso.run("group.delete", json!({ "id": id }));
        }
        Some(Question::DeleteSelected { emptied, also, .. }) => {
            details::delete(nesso, if also { emptied } else { Vec::new() });
        }
        Some(Question::Unsaved(_)) => tx.quit(),
        Some(Question::StartFromEmpty(_)) => nesso.handle(Event::Replace(Start::Empty), tx),
        Some(Question::Restore(backup)) => nesso.restore(backup, tx),
        Some(Question::SyncRemove(computer)) => {
            sync::work(nesso, sync::Work::Remove(computer.id), tx)
        }
        Some(Question::SyncClock) => sync::work(nesso, sync::Work::WriteAgain, tx),
        Some(Question::SyncReplace { path, .. }) => {
            sync::work(nesso, sync::Work::Link(path, Some(Choice::UseFolder)), tx)
        }
        None => {}
    }
}

fn choose_document(nesso: &mut Nesso, choice: Choice, tx: &mut Tx) {
    if let Some(Question::SyncReplace { path, .. }) = nesso.question.take() {
        sync::work(nesso, sync::Work::Link(path, Some(choice)), tx);
    }
}

/// What was done, said in a toast until its time is over.
pub struct Done {
    said: String,
    /// Whether it is the last change, that its button can take back.
    pub can_undo: bool,
    /// The file that its button opens, with the program the system has for it.
    pub opens: Option<PathBuf>,
    timer: ToastTimer,
}

impl Done {
    /// How long the toast stays, in seconds.
    const TIME: f64 = 10.0;

    /// It stays, with all its time left.
    pub fn held(said: String, can_undo: bool) -> Self {
        let timer = ToastTimer::Paused { left: Self::TIME };
        Self {
            said,
            can_undo,
            opens: None,
            timer,
        }
    }

    fn toast(&self, theme: &'static Theme) -> Toast {
        let button = |label| Button::new(label).variant(ButtonVariant::Outline);
        let undo = self.can_undo.then(|| button(t!("undo")).on_press(undo));
        let open = self.opens.clone().map(|file| {
            button(t!("open")).on_press(move |_: &mut Nesso, tx: &mut Tx| {
                tx.open_path(&file).expect("the file was just written");
            })
        });
        let start = match self.timer {
            ToastTimer::Running { due } => due - Self::TIME,
            _ => 0.0,
        };
        // The first line is the title.
        let (title, text) = match self.said.split_once('\n') {
            Some((title, text)) => (title, Some(text)),
            None => (&*self.said, None),
        };
        toast(
            theme,
            "done",
            Tone::Info,
            title,
            text,
            undo.into_iter().chain(open),
        )
        .on_close(|nesso: &mut Nesso| nesso.done = None)
        .on_hover_change(hold)
        .countdown(self.timer, Self::TIME, start)
    }
}

pub fn say(nesso: &mut Nesso, said: String, can_undo: bool, tx: &mut Tx) {
    show(nesso, Done::held(said, can_undo), tx);
}

pub fn show(nesso: &mut Nesso, done: Done, tx: &mut Tx) {
    nesso.done = Some(done);
    hold(nesso, false, tx);
}

/// The copy it went back to, and the plugins whose data is still that of now.
pub fn restored(nesso: &Nesso, restored: &Restored) -> Done {
    let mut said = t!(
        "notice.restored",
        date = recent(restored.backup.date, now())
    );
    let plugins = restored.stay.iter().map(|type_name| {
        let id = type_name.split('.').next().unwrap_or_default();
        let plugin = nesso.plugins.about.iter().find(|it| it.id == id);
        plugin.map_or(id, |plugin| &plugin.label).to_owned()
    });
    let plugins: BTreeSet<_> = plugins.collect();
    if !plugins.is_empty() {
        let plugins = language::list(&Vec::from_iter(plugins));
        said = format!("{said}\n{}", t!("notice.not-restored", plugins = plugins));
    }
    // A plugin turned on meanwhile can have dropped the step.
    let step = nesso.document().and_then(|document| document.next_undo());
    Done::held(said, restored.changed && step.is_some())
}

/// The time of the toast starts again when the pointer leaves it.
fn hold(nesso: &mut Nesso, over: bool, tx: &mut Tx) {
    if let Some(done) = &mut nesso.done {
        done.timer = ToastTimer::Paused { left: Done::TIME };
        if !over {
            let due = tx.clock() + Done::TIME;
            tx.wake_at(due);
            done.timer = ToastTimer::Running { due };
        }
    }
}

/// Closes the toast when its time is over.
pub fn poll(nesso: &mut Nesso, now: f64) -> bool {
    let over = |done: &mut Done| matches!(done.timer, ToastTimer::Running { due } if due <= now);
    nesso.done.take_if(over).is_some()
}

fn undo(nesso: &mut Nesso) {
    // What was being written comes after it: saving it closes the toast.
    explorer::finish_rename(nesso);
    if details::finish_edit(nesso) && nesso.done.is_some() {
        nesso.run("history.undo", json!({}));
    }
}

/// What went wrong stays until it is solved or closed.
pub fn toasts(nesso: &Nesso, theme: &'static Theme, window: (f32, f32)) -> El {
    let retry = |nesso: &mut Nesso| {
        if let Phase::Open(storage) = &nesso.phase {
            storage.retry();
        }
    };
    let problem = |key, title, error: &Option<Error>| {
        let why = explain(error.as_ref()?, About::Document);
        let retry = Button::new(t!("retry"))
            .variant(ButtonVariant::Outline)
            .on_press(retry);
        Some(toast(theme, key, Tone::Warning, title, Some(&why), [retry]))
    };
    let refused = nesso.refused.as_deref().map(|why| {
        let title = t!("notice.refused");
        let toast = toast(theme, "refused", Tone::Warning, title, Some(why), []);
        toast.on_close(|nesso: &mut Nesso| nesso.refused = None)
    });
    let [sync_stopped, sync_returned] = sync::notices(nesso, theme);
    let shown = [
        problem("save", t!("notice.save"), &nesso.problems.save),
        problem("backup", t!("notice.backup"), &nesso.problems.backup),
        refused,
        nesso.done.as_ref().map(|done| done.toast(theme)),
        news::notice(nesso, theme),
        updates::notice(nesso, theme),
        sync_stopped,
        sync_returned,
        // Last, at the bottom: when another goes away this doesn't move under the pointer.
        agents::request(nesso, theme).or_else(|| folders::request(nesso, theme)),
    ];
    // These are over them, and Rune draws what is part of a dialog over everything.
    let is_covered = nesso.question.is_some() || nesso.news.is_open;
    let dialog = nesso.settings.page.filter(|_| !is_covered);
    let dialog = dialog.map(|_| (settings::DIALOG, window));
    toast::toasts(theme, dialog, shown.into_iter().flatten())
}

pub fn not_open(theme: &'static Theme, (error, recovery): &NotOpen) -> El {
    let title = t!("not-open.title");
    let reason = explain(error, About::Document);
    let Some(recovery) = recovery else {
        let quit = Button::new(t!("quit"))
            .variant(ButtonVariant::Submit)
            .on_press(|_: &mut Nesso, tx: &mut Tx| tx.request_quit());
        return empty_state(theme, title, &reason, Some(quit.build(theme)));
    };
    let Recovery { backup, unseen, .. } = &**recovery;
    let date = backup.as_ref().map(|backup| date(backup.date));
    let detail = match &date {
        Some(date) => t!("not-open.backup", reason = reason, date = date),
        None => t!("not-open.no-backup", reason = reason),
    };
    let detail = match unseen {
        Some(why) => {
            let why = explain(why, About::Document);
            t!("not-open.unseen", detail = detail, why = why)
        }
        None => detail,
    };
    let restore = backup.as_ref().map(|backup| {
        let path = backup.path.clone();
        let press = move |nesso: &mut Nesso, tx: &mut Tx| {
            nesso.handle(Event::Replace(Start::Backup(path.clone())), tx);
        };
        let restore = Button::new(t!("restore")).variant(ButtonVariant::Submit);
        restore.on_press(press).build(theme)
    });
    let start = move |nesso: &mut Nesso, tx: &mut Tx| match &date {
        Some(date) => nesso.question = Some(Question::StartFromEmpty(date.clone())),
        None => nesso.handle(Event::Replace(Start::Empty), tx),
    };
    let start = Button::new(t!("start-from-empty"))
        .variant(ButtonVariant::Outline)
        .on_press(start);
    let start = start.build(theme).key(START);
    let buttons = row().gap(8.0).children(restore).child(start);
    empty_state(theme, title, &detail, Some(buttons))
}

/// What an error is about, which its code alone doesn't say.
#[derive(Clone, Copy)]
pub enum About {
    Document,
    /// One of the previous Nesso, to import.
    Backup,
    Sync,
}

/// The errors a person can meet, in their language. The others stay as the host says them, in
/// English: they are for who writes plugins, or shouldn't happen.
pub fn explain(error: &Error, about: About) -> String {
    use About::{Backup, Document, Sync};
    let message = &error.message;
    let text = match (error.code, about, &error.reason) {
        (ErrorCode::Core(nesso_core::ErrorCode::IdenticalRelations), ..) => {
            t!("error.identical-relations")
        }
        (ErrorCode::FileTooLong, ..) => t!("error.file-too-long"),
        (ErrorCode::InUse, ..) => t!("error.in-use"),
        (ErrorCode::Missing, ..) => t!("error.missing"),
        (ErrorCode::NameTooLong { limit, length }, ..) => {
            return t!("error.name-too-long", limit = limit, length = length);
        }
        (ErrorCode::NewerFormat, Document, _) => t!("error.newer"),
        (ErrorCode::NewerFormat, Backup, _) => t!("error.backup-newer"),
        (ErrorCode::NewerFormat, Sync, _) => t!("sync.newer"),
        (ErrorCode::NoSharedFolder, _, Some(folder)) => {
            let folder = display_path(Path::new(folder));
            return t!("error.no-shared-folder", folder = folder);
        }
        (ErrorCode::FolderNotReady, _, Some(reason)) => {
            return t!("error.sync-file", reason = reason);
        }
        (ErrorCode::FolderNotReady, ..) => t!("sync.waiting-files"),
        (ErrorCode::NoBackupFolder, _, Some(folder)) => {
            let folder = display_path(Path::new(folder));
            return t!("error.no-backup-folder", folder = folder);
        }
        (ErrorCode::NoPluginFolder, _, Some(folder)) => {
            return t!(
                "error.no-plugin-folder",
                folder = in_home(Path::new(folder))
            );
        }
        (ErrorCode::PluginWantsMore, _, Some(id)) => {
            return t!("error.plugin-wants-more", id = id);
        }
        (ErrorCode::Core(nesso_core::ErrorCode::RecordTypeInUse), _, Some(reason)) => {
            return t!("error.old-records", reason = reason);
        }
        (ErrorCode::OwnFile, ..) => t!("error.own-file"),
        (ErrorCode::UnusableBackup, _, Some(reason)) => {
            return t!("error.unusable-backup", reason = reason);
        }
        (ErrorCode::OlderFormat, Document, _) => t!("error.older"),
        (ErrorCode::OlderFormat, Backup, _) => t!("error.backup-older"),
        (ErrorCode::InvalidSettings, _, Some(reason)) => {
            return t!("error.settings", reason = reason);
        }
        (ErrorCode::Disk, _, Some(reason)) => return t!("error.disk", reason = reason),
        (ErrorCode::Damaged, Document, Some(reason)) => {
            return t!("error.damaged", reason = reason);
        }
        (ErrorCode::Damaged, Backup, Some(reason)) => {
            return t!("error.backup-damaged", reason = reason);
        }
        (ErrorCode::Damaged, Backup, None) => t!("error.backup-unknown"),
        // It has no name for who didn't write the plugin.
        (ErrorCode::PluginFailed, _, Some(reason)) => reason,
        _ => message,
    };
    text.into()
}
