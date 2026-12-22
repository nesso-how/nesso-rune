//! The state of the window, and the document from opening to closing.

use crate::{
    explorer::{self, Explorer},
    messages::{self, Question},
};
use nesso_core::{Author, Permissions};
use nesso_host::{
    Caller, Error,
    storage::{Problems, Storage},
};
use nesso_ui::components::panel_header::window_header;
use nesso_ui::components::split_view::{PaneState, pane, split_view};
use nesso_ui::{root, theme, tooltips};
use rune::machine::Effects;
use rune::{AppHandle, Cx, El, KeyEvent, QuitReason, QuitResponse, Tx, col};
use serde_json::{Value as Json, json};
use std::{mem, path::PathBuf, time::SystemTime};

pub struct Nesso {
    pub phase: Phase,
    handle: AppHandle<Nesso>,
    pub explorer: Explorer,
    pub sidebar: PaneState,
    pub question: Option<Question>,
    pub problems: Problems,
    /// Why the last change wasn't made.
    pub refused: Option<String>,
}

pub enum Phase {
    Opening,
    Open(Box<Storage>),
    NotOpen(Error),
    /// The storage is with the task that closes it.
    Closing,
}

/// Opening and closing each have one answer at a time, so a late one can't be taken for another.
pub enum Event {
    Opened(Result<Box<Storage>, Error>),
    Close,
    Closed(Result<(), (Box<Storage>, Error)>),
}

enum Effect {
    Show,
    Save(Box<Storage>),
    WarnUnsaved(Error),
    Quit,
}

fn step(phase: &mut Phase, event: Event) -> Effects<Effect> {
    let (next, effects) = match (mem::replace(phase, Phase::Closing), event) {
        (Phase::Opening, Event::Opened(Ok(storage))) => {
            (Phase::Open(storage), Effects::one(Effect::Show))
        }
        (Phase::Opening, Event::Opened(Err(error))) => (Phase::NotOpen(error), Effects::none()),
        (Phase::Open(storage), Event::Close) => {
            (Phase::Closing, Effects::one(Effect::Save(storage)))
        }
        (Phase::Closing, Event::Closed(Err((storage, error)))) => (
            Phase::Open(storage),
            Effects::one(Effect::WarnUnsaved(error)),
        ),
        (Phase::Closing, Event::Closed(Ok(())))
        // Until it is open, there is nothing to lose.
        | (Phase::Opening | Phase::NotOpen(_), Event::Close) => {
            (Phase::Closing, Effects::one(Effect::Quit))
        }
        (phase, _) => (phase, Effects::none()),
    };
    *phase = next;
    effects
}

impl Nesso {
    pub fn new(handle: AppHandle<Self>) -> Self {
        Self {
            phase: Phase::Opening,
            handle,
            explorer: Explorer::new(),
            sidebar: pane(260.0),
            question: None,
            problems: Problems::default(),
            refused: None,
        }
    }

    pub fn open(&mut self, folder: Result<PathBuf, Error>) {
        if !matches!(self.phase, Phase::Opening) {
            return;
        }
        let handle = self.handle.clone();
        self.work("open document", move || {
            let on_problems = move |problems: &Problems| {
                let problems = problems.clone();
                handle.update(|nesso, _| nesso.problems = problems);
            };
            let storage = folder.and_then(|folder| Storage::open(&folder, now, on_problems));
            Event::Opened(storage.map(Box::new))
        });
    }

    /// Does it off the UI thread, and then handles its event.
    fn work(&self, name: &str, work: impl FnOnce() -> Event + Send + 'static) {
        let handle = self.handle.clone();
        let task = move || {
            let event = work();
            handle.update(|nesso, tx| nesso.handle(event, tx));
        };
        rune::task::spawn(name, task).expect("the system has a thread to give");
    }

    pub fn handle(&mut self, event: Event, tx: &mut Tx) {
        for effect in step(&mut self.phase, event) {
            self.apply(effect, tx);
        }
    }

    fn apply(&mut self, effect: Effect, tx: &mut Tx) {
        match effect {
            Effect::Show => self.show(),
            Effect::Save(storage) => {
                self.work("close document", || Event::Closed(storage.close()));
            }
            Effect::WarnUnsaved(error) => {
                self.question = Some(Question::Unsaved(error.message));
            }
            Effect::Quit => tx.quit(),
        }
    }

    /// Closing the window comes here too. The answer is no until everything is on disk.
    pub fn quit(&mut self, reason: QuitReason, tx: &mut Tx) -> QuitResponse {
        explorer::finish_rename(self);
        let effects = match step(&mut self.phase, Event::Close) {
            // Saying no to the system would cancel the logout, so this one time the window waits.
            Effects::One(Effect::Save(storage)) if reason.is_session_end() => {
                step(&mut self.phase, Event::Closed(storage.close()))
            }
            effects => effects,
        };
        for effect in effects {
            if matches!(effect, Effect::Quit) {
                return QuitResponse::Quit;
            }
            self.apply(effect, tx);
        }
        QuitResponse::Defer
    }

    /// Runs a command for the person, and shows its result, or why it was refused.
    pub fn run(&mut self, command: &str, params: Json) -> Option<Json> {
        self.change(|storage, person| storage.run(command, params, person))
    }

    /// The same for a change made of several commands.
    pub fn change(
        &mut self,
        change: impl FnOnce(&mut Storage, &Caller) -> Result<Json, Error>,
    ) -> Option<Json> {
        let Phase::Open(storage) = &mut self.phase else {
            self.refused = Some("The document is closing".into());
            return None;
        };
        let person = Caller {
            author: Author::Person,
            permissions: Permissions::All,
        };
        match change(storage, &person) {
            Ok(answer) => {
                self.refused = None;
                self.show();
                Some(answer)
            }
            Err(error) => {
                self.refused = Some(error.message);
                None
            }
        }
    }

    pub fn show(&mut self) {
        if let Phase::Open(storage) = &self.phase {
            self.explorer.show(storage.document());
        }
    }
}

fn now() -> i64 {
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    time.map_or(0, |time| time.as_millis() as i64)
}

pub fn on_key(nesso: &mut Nesso, key: &KeyEvent, _: &mut Tx) -> bool {
    // A dialog keeps the keys for itself.
    let ours = key.is_command('z') && nesso.question.is_none();
    if ours {
        let command = if key.mods.shift {
            "history.redo"
        } else {
            "history.undo"
        };
        nesso.run(command, json!({}));
    }
    ours
}

pub fn view(nesso: &Nesso, cx: &mut Cx<Nesso>) -> El {
    let theme = theme(cx.system_dark());
    cx.help_look(tooltips(theme));
    let mut overlays = Vec::new();
    let system = cx.chrome_insets();
    let main = |start, title, content: Option<El>| {
        col()
            .w_full()
            .h_full()
            .child(window_header(theme, (start, system.trailing), title, []))
            .children(messages::notices(nesso, theme))
            .children(content.map(|content| content.grow(1.0).min_h(0.0)))
    };
    let window = match &nesso.phase {
        Phase::Opening => main(system.leading, "", None),
        Phase::NotOpen(error) => main(system.leading, "", Some(messages::not_open(theme, error))),
        Phase::Open(_) | Phase::Closing => {
            messages::question(nesso, theme, &mut overlays);
            let side = explorer::view(nesso, theme, system.leading, &mut overlays);
            let center = explorer::center(nesso, theme);
            split_view(main(0.0, explorer::title(nesso), center))
                .sidebar(&nesso.sidebar, |nesso: &mut Nesso| &mut nesso.sidebar, side)
                .region_labels("Explorer", "")
                .grip_labels("Resize the Explorer", "")
                .build(theme)
        }
    };
    root(window.fill(theme.c.bg_base), overlays)
}

#[cfg(test)]
mod tests;
