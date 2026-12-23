//! What the window says and asks.

use crate::window::Nesso;
use nesso_host::Error;
use nesso_ui::Theme;
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::checkbox::Checkbox;
use nesso_ui::components::confirmation::confirmation;
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::notice::notice;
use rune::{El, Tx};
use serde_json::json;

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
    /// Only for a concept in several projects.
    DeleteConcept {
        id: String,
        name: String,
        projects: usize,
    },
    /// Closing failed, for this reason.
    Unsaved(String),
}

pub fn question(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let Some(question) = &nesso.question else {
        return;
    };
    let close = |nesso: &mut Nesso| nesso.question = None;
    let mut keep_them = None;
    let detail;
    let (title, text, no, yes) = match question {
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
                let toggle = |nesso: &mut Nesso| {
                    if let Some(Question::DeleteProject { keep, .. }) = &mut nesso.question {
                        *keep = !*keep;
                    }
                };
                let checkbox = Checkbox::new(*keep).label(label).wrap().on_toggle(toggle);
                keep_them = Some(checkbox.build(theme));
            }
            (
                format!("Delete “{name}”?"),
                "Concepts that are only in this project are deleted too, with their relations. \
                 The others stay in the graph. You can undo this.",
                "Cancel",
                "Delete",
            )
        }
        Question::DeleteGroup { name, .. } => (
            format!("Delete the group “{name}”?"),
            "Its projects stay, without a group. You can undo this.",
            "Cancel",
            "Delete",
        ),
        Question::DeleteConcept { name, projects, .. } => {
            detail = format!(
                "It is in {projects} projects, and is deleted from all of them, with its \
                 relations. You can undo this."
            );
            (
                format!("Delete “{name}”?"),
                detail.as_str(),
                "Cancel",
                "Delete",
            )
        }
        Question::Unsaved(reason) => {
            detail = format!("The last changes aren't saved and would be lost. {reason}.");
            (
                "Close without saving?".into(),
                detail.as_str(),
                "Keep open",
                "Close without saving",
            )
        }
    };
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
    confirmation("question", &title, text, keep_them, buttons)
        .open(true)
        .focus_return(match question {
            Question::DeleteConcept { .. } => crate::details::MENU,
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
        Some(Question::DeleteConcept { id, .. }) => {
            nesso.run("concept.delete", json!({ "id": id }));
        }
        Some(Question::Unsaved(_)) => tx.quit(),
        None => {}
    }
}

pub fn notices(nesso: &Nesso, theme: &'static Theme) -> impl Iterator<Item = El> {
    let retry = |nesso: &mut Nesso| {
        if let crate::window::Phase::Open(storage) = &nesso.phase {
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

pub fn not_open(theme: &'static Theme, error: &Error) -> El {
    let quit = Button::new("Quit")
        .variant(ButtonVariant::Submit)
        .on_press(|_: &mut Nesso, tx: &mut Tx| tx.request_quit());
    let title = "Your document didn't open";
    empty_state(theme, title, &error.message, Some(quit.build(theme)))
}
