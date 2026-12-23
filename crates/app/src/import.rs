//! The dialog that imports from the previous Nesso, and the toast that undoes it.

use crate::{details, explorer, messages::date, search, window::Nesso};
use nesso_host::{
    Error,
    import::{Import, latest, read},
};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::dialog::dialog;
use nesso_ui::components::link::link;
use nesso_ui::components::toast::{toast, toasts};
use nesso_ui::{Theme, icons};
use rune::machine::{Attempt, Effects, Seq};
use rune::{El, FileDialogOptions, Tx, col, icon, row, text};
use serde_json::json;
use std::{mem, path::PathBuf};

/// What opens the dialog, in the window and in the search.
pub const NAME: &str = "Import from Nesso";
pub const KEY: &str = "import";
/// How long the toast stays, in seconds.
const TOAST: f64 = 10.0;

#[derive(Default)]
pub struct Importing {
    pub phase: Phase,
    attempts: Seq,
    /// Where the previous Nesso keeps its settings.
    pub previous: Option<PathBuf>,
    /// What was imported, and when to stop saying it.
    pub toast: Option<(String, f64)>,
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
                Err(error) => Phase::Failed(error.message),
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
    let projects = count(import.projects, "project");
    let concepts = count(import.concepts, "concept");
    let added = nesso.change(|storage, person| {
        storage.import(import, person)?;
        Ok(json!({}))
    });
    if added.is_some() {
        nesso.graph.camera.refit();
        details::go(nesso, None, None);
        let until = tx.clock() + TOAST;
        tx.wake_at(until);
        nesso.import.toast = Some((format!("Imported {projects} and {concepts}"), until));
    }
}

/// Closes the toast when its time is over.
pub fn poll(nesso: &mut Nesso, now: f64) -> bool {
    let toast = &mut nesso.import.toast;
    toast.take_if(|(_, until)| *until <= now).is_some()
}

fn undo(nesso: &mut Nesso) {
    // What was being written comes after the import: saving it closes the toast.
    explorer::finish_rename(nesso);
    if details::finish_edit(nesso) && nesso.import.toast.is_some() {
        nesso.run("history.undo", json!({}));
    }
}

fn choose(_: &mut Nesso, tx: &mut Tx) {
    let options = FileDialogOptions::new().filter("Nesso backup", &["json"]);
    tx.open_file(options, |nesso: &mut Nesso, file, tx| match file {
        Ok(Some(file)) => handle(nesso, Event::Choose(file), tx),
        Ok(None) => {}
        Err(error) => {
            let reason = format!("The system can't show its files ({error}); try again");
            handle(nesso, Event::CannotChoose(reason), tx);
        }
    });
}

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let undo = Button::new("Undo")
        .variant(ButtonVariant::Outline)
        .on_press(undo);
    let shown = nesso.import.toast.as_ref();
    overlays.push(toasts(
        theme,
        shown.map(|(message, _)| toast(theme, "imported", message, undo)),
    ));

    let name = |file: &Option<PathBuf>| match file {
        None => "Latest backup".into(),
        Some(file) => {
            let name = file.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        }
    };
    let mut ready = None;
    let (title, detail) = match &nesso.import.phase {
        Phase::Closed => return,
        Phase::Reading { file, .. } => (name(file), "Reading…".into()),
        Phase::Ready { file, import } => {
            ready = Some(import).filter(|import| !is_empty(import));
            (name(file), contents(import))
        }
        Phase::NotFound => (
            "No backup found".into(),
            "Create one in the settings of your current Nesso, then choose its file here.".into(),
        ),
        Phase::Failed(reason) => ("This didn't work".into(), format!("{reason}.")),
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
    let another = link(theme, "Choose another file…").on_press(choose);
    let about = "Each map becomes a project. Your current Nesso stays as it is, and changes you \
                 make there later won't arrive here. Importing again adds a second copy.";
    let body = col()
        .w_full()
        .gap(10.0)
        .child(file)
        .child(row().child(another.build(theme)))
        .child(small(about.into()))
        .child(small(left_out(ready)));

    let close = |nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Close, tx);
    let buttons = [
        Button::new("Cancel")
            .variant(ButtonVariant::Outline)
            .on_press(close),
        Button::new("Import")
            .variant(ButtonVariant::Submit)
            .disabled(ready.is_none())
            .on_press(|nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Confirm, tx)),
    ];
    let buttons = buttons.map(|button| button.build(theme));
    dialog("import-dialog", NAME, body, buttons)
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
        return format!("{date} · Nothing to import");
    }
    let maps = count(import.projects, "map");
    let concepts = count(import.concepts, "concept");
    let relations = count(import.relations, "relation");
    format!("{date} · {maps}, {concepts}, {relations}")
}

fn left_out(import: Option<&Import>) -> String {
    let mut text = "Left out: colors and text styles of the maps, and what plugins saved, such \
                    as reviews."
        .to_owned();
    let (own, same) = import.map_or((0, 0), |import| {
        (import.self_relations, import.identical_relations)
    });
    if own > 0 {
        let own = count(own, "relation");
        text += &format!(" Also {own} from a concept to itself.");
    }
    if same > 0 {
        let same = count(same, "relation");
        text += &format!(" Also {same} identical to another.");
    }
    text
}

pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}
