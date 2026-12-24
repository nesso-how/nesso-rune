//! The dialog that imports from the previous Nesso, and the toast that undoes it.

use crate::{
    details, explorer,
    messages::{About, explain},
    search,
    window::Nesso,
};
use nesso_host::{
    Error,
    import::{Import, latest, read},
};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::dialog::dialog;
use nesso_ui::components::link::link;
use nesso_ui::components::toast::{Toast, ToastTimer, Tone, toast};
use nesso_ui::{Theme, icons, language::date, plural, t};
use rune::machine::{Attempt, Effects, Seq};
use rune::{El, FileDialogOptions, Tx, col, icon, row, text};
use serde_json::json;
use std::{mem, path::PathBuf};

/// What opens the dialog, in the window and in the search.
pub const KEY: &str = "import";
/// How long the toast stays, in seconds.
const TOAST: f64 = 10.0;
/// The toast stays, with all its time left.
pub const HELD: ToastTimer = ToastTimer::Paused { left: TOAST };

#[derive(Default)]
pub struct Importing {
    pub phase: Phase,
    attempts: Seq,
    /// Where the previous Nesso keeps its settings.
    pub previous: Option<PathBuf>,
    /// What was imported, and when to stop saying it.
    pub toast: Option<(String, ToastTimer)>,
}

/// `file` is None for the latest backup.
#[derive(Default)]
pub enum Phase {
    #[default]
    Closed,
    Reading {
        attempt: Attempt,
        file: Option<PathBuf>,
    },
    Ready {
        file: Option<PathBuf>,
        import: Import,
    },
    NotFound,
    /// Why, and what to do.
    Failed(String),
}

pub enum Event {
    Open,
    Choose(PathBuf),
    CannotChoose(String),
    /// None if there is no backup.
    Read(Attempt, Result<Option<Import>, Error>),
    Confirm,
    Close,
}

pub enum Effect {
    Read(Attempt, Option<PathBuf>),
    Import(Import),
}

impl Phase {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::Closed)
    }
}

pub fn step(phase: &mut Phase, attempts: &mut Seq, event: Event) -> Effects<Effect> {
    let mut read = |file: Option<PathBuf>| {
        let attempt = attempts.next();
        let effect = Effect::Read(attempt, file.clone());
        (Phase::Reading { attempt, file }, Effects::one(effect))
    };
    let (next, effects) = match (mem::take(phase), event) {
        (Phase::Closed, Event::Open) => read(None),
        (Phase::Closed, _) | (_, Event::Close) => (Phase::Closed, Effects::none()),
        (_, Event::Choose(file)) => read(Some(file)),
        (_, Event::CannotChoose(reason)) => (Phase::Failed(reason), Effects::none()),
        (Phase::Reading { attempt, file }, Event::Read(answered, result))
            if attempt == answered =>
        {
            let next = match result {
                Ok(Some(import)) => Phase::Ready { file, import },
                Ok(None) => Phase::NotFound,
                Err(error) => Phase::Failed(explain(&error, About::Backup)),
            };
            (next, Effects::none())
        }
        (Phase::Ready { import, .. }, Event::Confirm) => {
            (Phase::Closed, Effects::one(Effect::Import(import)))
        }
        (phase, _) => (phase, Effects::none()),
    };
    *phase = next;
    effects
}

pub fn open(nesso: &mut Nesso, tx: &mut Tx) {
    handle(nesso, Event::Open, tx);
}

fn handle(nesso: &mut Nesso, event: Event, tx: &mut Tx) {
    let Importing {
        phase, attempts, ..
    } = &mut nesso.import;
    for effect in step(phase, attempts, event) {
        match effect {
            Effect::Read(attempt, file) => {
                let previous = nesso.import.previous.clone();
                let work = move || {
                    let file = match (file, previous) {
                        (None, Some(previous)) => latest(&previous),
                        (file, _) => Ok(file),
                    };
                    let import = file.and_then(|file| file.map(|file| read(&file)).transpose());
                    Event::Read(attempt, import)
                };
                nesso.work("read backup", work, handle);
            }
            Effect::Import(import) => add(nesso, import, tx),
        }
    }
}

/// If it is refused, the window says why, as for any other change.
fn add(nesso: &mut Nesso, import: Import, tx: &mut Tx) {
    let said = done(import.projects, import.concepts);
    let added = nesso.change(|storage, person| {
        storage.import(import, person)?;
        Ok(json!({}))
    });
    if added.is_some() {
        nesso.graph.camera.refit();
        details::go(nesso, None, None);
        nesso.import.toast = Some((said, HELD));
        hold(nesso, false, tx);
    }
}

/// What the toast says.
pub fn done(projects: usize, concepts: usize) -> String {
    let projects = plural!("count.projects", projects);
    let concepts = plural!("count.concepts", concepts);
    t!("import.done", projects = projects, concepts = concepts)
}

/// Closes the toast when its time is over.
pub fn poll(nesso: &mut Nesso, now: f64) -> bool {
    let toast = &mut nesso.import.toast;
    let over = |timer: &ToastTimer| matches!(timer, ToastTimer::Running { due } if *due <= now);
    toast.take_if(|(_, timer)| over(timer)).is_some()
}

/// The time of the toast starts again when the pointer leaves it.
fn hold(nesso: &mut Nesso, over: bool, tx: &mut Tx) {
    if let Some((_, timer)) = &mut nesso.import.toast {
        *timer = HELD;
        if !over {
            let due = tx.clock() + TOAST;
            tx.wake_at(due);
            *timer = ToastTimer::Running { due };
        }
    }
}

pub fn done_toast(nesso: &Nesso, theme: &'static Theme) -> Option<Toast> {
    let (message, timer) = nesso.import.toast.as_ref()?;
    let undo = Button::new(t!("undo"))
        .variant(ButtonVariant::Outline)
        .on_press(undo);
    let start = match timer {
        ToastTimer::Running { due } => due - TOAST,
        _ => 0.0,
    };
    let toast = toast(theme, "imported", Tone::Info, message, None, [undo])
        .on_close(|nesso: &mut Nesso| nesso.import.toast = None)
        .on_hover_change(hold)
        .countdown(*timer, TOAST, start);
    Some(toast)
}

fn undo(nesso: &mut Nesso) {
    // What was being written comes after the import: saving it closes the toast.
    explorer::finish_rename(nesso);
    if details::finish_edit(nesso) && nesso.import.toast.is_some() {
        nesso.run("history.undo", json!({}));
    }
}

fn choose(_: &mut Nesso, tx: &mut Tx) {
    let options = FileDialogOptions::new().filter(t!("import.file-type"), &["json"]);
    tx.open_file(options, |nesso: &mut Nesso, file, tx| match file {
        Ok(Some(file)) => handle(nesso, Event::Choose(file), tx),
        Ok(None) => {}
        Err(error) => {
            let reason = t!("error.no-file-chooser", reason = error);
            handle(nesso, Event::CannotChoose(reason), tx);
        }
    });
}

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let name = |file: &Option<PathBuf>| match file {
        None => t!("import.latest").into(),
        Some(file) => {
            let name = file.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        }
    };
    let mut ready = None;
    let (title, detail) = match &nesso.import.phase {
        Phase::Closed => return,
        Phase::Reading { file, .. } => (name(file), t!("import.reading").into()),
        Phase::Ready { file, import } => {
            ready = Some(import).filter(|import| !is_empty(import));
            (name(file), contents(import))
        }
        Phase::NotFound => (
            t!("import.not-found.title").into(),
            t!("import.not-found.text").into(),
        ),
        Phase::Failed(reason) => (t!("import.failed.title").into(), format!("{reason}.")),
    };
    let small = |content: String| {
        let small = text(content).font(theme.ty.small_medium.lh(17.0));
        small.color(theme.c.text_muted).wrap().w_full()
    };
    let title = text(title).font(theme.ty.ui).color(theme.c.text_base);
    let lines = col().grow(1.0).shrink().min_w(0.0);
    let file = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .padding(12.0)
        .radius(theme.radius.md)
        .fill(theme.c.bg_deep)
        .child(icon(&icons::FILE, 18.0).color(theme.c.icon_muted))
        .child(lines.child(title.truncate()).child(small(detail)));
    let another = link(theme, t!("import.choose")).on_press(choose);
    let body = col()
        .w_full()
        .gap(10.0)
        .child(file)
        .child(row().child(another.build(theme)))
        .child(small(t!("import.about").into()))
        .child(small(left_out(ready)));

    let close = |nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Close, tx);
    let buttons = [
        Button::new(t!("cancel"))
            .variant(ButtonVariant::Outline)
            .on_press(close),
        Button::new(t!("import"))
            .variant(ButtonVariant::Submit)
            .disabled(ready.is_none())
            .on_press(|nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Confirm, tx)),
    ];
    let buttons = buttons.map(|button| button.build(theme));
    dialog("import-dialog", t!("import.name"), body, buttons)
        .open(true)
        .focus_return(if nesso.explorer.empty {
            KEY
        } else {
            search::KEY
        })
        .on_close_tx(close)
        .build(theme, overlays);
}

/// Saved before anything was written in it.
fn is_empty(import: &Import) -> bool {
    import.groups + import.projects + import.concepts == 0
}

fn contents(import: &Import) -> String {
    let date = date(import.date);
    if is_empty(import) {
        return t!("import.nothing", date = date);
    }
    t!(
        "import.contents",
        date = date,
        maps = plural!("count.maps", import.projects),
        concepts = plural!("count.concepts", import.concepts),
        relations = plural!("count.relations", import.relations),
        ratings = plural!("count.ratings", import.ratings)
    )
}

fn left_out(import: Option<&Import>) -> String {
    let mut sentences = vec![t!("import.left-out").to_owned()];
    let (own, same) = import.map_or((0, 0), |import| {
        (import.self_relations, import.identical_relations)
    });
    if own > 0 {
        sentences.push(plural!("import.self-relations", own));
    }
    if same > 0 {
        sentences.push(plural!("import.identical-relations", same));
    }
    sentences.join(" ")
}
