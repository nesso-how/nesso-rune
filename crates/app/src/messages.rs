//! What the window says and asks.

use crate::{
    details,
    explorer::name,
    window::{Event, Nesso, NotOpen, Phase, Start},
};
use nesso_core::Id;
use nesso_host::{Error, storage::Recovery};
use nesso_ui::Theme;
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::checkbox::Checkbox;
use nesso_ui::components::confirmation::confirmation;
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::notice::notice;
use rune::{El, LocalTime, Tx, locale::DateLocaleData, row};
use serde_json::json;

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
}

pub fn question(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let Some(question) = &nesso.question else {
        return;
    };
    let close = |nesso: &mut Nesso| nesso.question = None;
    // Whether it is on, and what it says.
    let mut choice = None;
    let (mut no, mut yes) = ("Cancel", "Delete");
    let (title, text) = match question {
        Question::DeleteProject {
            name,
            only_here,
            keep,
            ..
        } => {
            if *only_here > 0 {
                let label = match only_here {
                    1 => "Keep the concept that is only in this project".into(),
                    n => format!("Keep the {n} concepts that are only in this project"),
                };
                choice = Some((*keep, label));
            }
            (
                format!("Delete “{name}”?"),
                "Concepts that are only in this project are deleted too, with their relations. \
                 The others stay in the graph. You can undo this."
                    .into(),
            )
        }
        Question::DeleteGroup { name, .. } => (
            format!("Delete the group “{name}”?"),
            "Its projects stay, without a group. You can undo this.".into(),
        ),
        Question::DeleteSelected {
            shared,
            emptied,
            also,
        } => {
            let label = match emptied.len() {
                0 => None,
                1 => Some("Also delete the project that is left empty".into()),
                n => Some(format!("Also delete the {n} projects that are left empty")),
            };
            choice = label.map(|label| (*also, label));
            let concept = nesso.details.concept();
            let what = concept.map_or_else(
                || nesso.details.count(),
                |concept| format!("“{}”", name(concept)),
            );
            let text = match (concept, shared) {
                (Some(_), 0) => "Its relations are deleted too. You can undo this.".into(),
                (Some(_), _) => format!(
                    "It is in {} projects, and is deleted from all of them, with its relations. \
                     You can undo this.",
                    nesso.details.projects.len()
                ),
                (None, 0) => "Concepts are deleted with their relations. You can undo this.".into(),
                (None, _) => format!(
                    "{} in several projects. Concepts are deleted from all their projects, with \
                     their relations. You can undo this.",
                    match shared {
                        1 => "One of the concepts is".into(),
                        n => format!("{n} of the concepts are"),
                    }
                ),
            };
            (format!("Delete {what}?"), text)
        }
        Question::Unsaved(reason) => {
            (no, yes) = ("Keep open", "Close without saving");
            (
                "Close without saving?".into(),
                format!("The last changes aren't saved and would be lost. {reason}."),
            )
        }
        Question::StartFromEmpty(date) => {
            yes = "Start from empty";
            (
                "Start from empty?".into(),
                format!(
                    "You can still restore the backup from {date}. If you start from empty, the \
                     document and its backups are set aside in their folder, and Nesso no longer \
                     offers to restore them."
                ),
            )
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
    let buttons = [
        Button::new(no)
            .variant(ButtonVariant::Outline)
            .on_press(close)
            .build(theme),
        Button::new(yes)
            .variant(ButtonVariant::Submit)
            .on_press(confirm)
            .build(theme),
    ];
    confirmation("question", &title, &text, choice, buttons)
        .open(true)
        .focus_return(match question {
            Question::DeleteSelected { .. } => details::MENU,
            Question::StartFromEmpty(_) => START,
            _ => crate::explorer::KEY,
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
        None => {}
    }
}

pub fn notices(nesso: &Nesso, theme: &'static Theme) -> impl Iterator<Item = El> {
    let retry = |nesso: &mut Nesso| {
        if let Phase::Open(storage) = &nesso.phase {
            storage.retry();
        }
    };
    let problem = |key, title, error: &Error| {
        let button = Button::new("Retry")
            .variant(ButtonVariant::Outline)
            .on_press(retry);
        notice(theme, key, title, &error.message, button)
    };
    let save = nesso.problems.save.as_ref();
    let backup = nesso.problems.backup.as_ref();
    let refused = nesso.refused.as_ref().map(|reason| {
        let dismiss = Button::new("Dismiss")
            .variant(ButtonVariant::Outline)
            .on_press(|nesso: &mut Nesso| nesso.refused = None);
        notice(theme, "refused", "That didn't work", reason, dismiss)
    });
    [
        save.map(|error| problem("save", "The last changes aren't saved", error)),
        backup.map(|error| problem("backup", "Today's backup is missing", error)),
        refused,
    ]
    .into_iter()
    .flatten()
}

pub fn not_open(theme: &'static Theme, (error, recovery): &NotOpen) -> El {
    let title = "Your document didn't open";
    let Some(Recovery { backup, .. }) = recovery else {
        let quit = Button::new("Quit")
            .variant(ButtonVariant::Submit)
            .on_press(|_: &mut Nesso, tx: &mut Tx| tx.request_quit());
        return empty_state(theme, title, &error.message, Some(quit.build(theme)));
    };
    let date = backup.as_ref().map(|backup| date(backup.date));
    let backups = match &date {
        Some(date) => format!(
            "The latest backup that can be read is from {date}. Restoring it loses what you \
             changed later."
        ),
        None => "There is no backup that can be read.".into(),
    };
    let restore = backup.as_ref().map(|backup| {
        let path = backup.path.clone();
        let press = move |nesso: &mut Nesso, tx: &mut Tx| {
            nesso.handle(Event::Replace(Start::Backup(path.clone())), tx);
        };
        let restore = Button::new("Restore").variant(ButtonVariant::Submit);
        restore.on_press(press).build(theme)
    });
    let start = move |nesso: &mut Nesso, tx: &mut Tx| match &date {
        Some(date) => nesso.question = Some(Question::StartFromEmpty(date.clone())),
        None => nesso.handle(Event::Replace(Start::Empty), tx),
    };
    let start = Button::new("Start from empty")
        .variant(ButtonVariant::Outline)
        .on_press(start);
    let start = start.build(theme).key(START);
    let buttons = row().gap(8.0).children(restore).child(start);
    let detail = format!("{}. {backups}", error.message);
    empty_state(theme, title, &detail, Some(buttons))
}

/// When a backup was made, on the person's clock.
pub fn date(at: i64) -> String {
    let at = LocalTime::at(at);
    let month = &DateLocaleData::default().months[at.month as usize - 1];
    let (day, year, hour, minute) = (at.day, at.year, at.hour, at.minute);
    format!("{day} {month} {year}, {hour:02}:{minute:02}")
}
