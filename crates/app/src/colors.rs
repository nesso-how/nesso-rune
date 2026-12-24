//! The color picker that the `ui.color` of a plugin opens.

use crate::{center, window::Nesso};
use nesso_ui::Theme;
use nesso_ui::components::color_picker::{ColorChange, ColorState, color_picker};
use rune::{El, Tx};
use rune_psychoscript::{Data, Press};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Picker {
    state: ColorState,
    open: Option<Open>,
}

struct Open {
    /// The `onChange` it was opened with, which knows the records it was drawn for.
    on_change: Option<Press>,
    about: About,
}

impl Picker {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

/// What a picker is about. If it changes, a color would go to other records, or to none.
#[derive(PartialEq)]
struct About {
    project: Option<String>,
    selected: Vec<String>,
    view: Option<String>,
    closed: BTreeSet<String>,
    /// A plugin that starts again has forgotten the color it was trying.
    restarts: usize,
}

fn about(nesso: &Nesso) -> About {
    About {
        project: nesso.explorer.open.clone(),
        selected: nesso.details.selected.clone(),
        view: center::shown(nesso).map(|view| view.id.clone()),
        closed: nesso.details.closed.clone(),
        restarts: nesso.plugins.restarts(),
    }
}

pub fn open(nesso: &mut Nesso, state: ColorState, on_change: Option<Press>) {
    let about = about(nesso);
    let open = Some(Open { on_change, about });
    nesso.picker = Picker { state, open };
}

/// Closes a picker that is no longer about what it was, without choosing its color.
pub fn poll(nesso: &mut Nesso, tx: &mut Tx) -> bool {
    let open = &nesso.picker.open;
    let is_over = open.as_ref().is_some_and(|it| it.about != about(nesso));
    if is_over {
        send(nesso, ColorChange::Cancel, tx);
        nesso.picker.open = None;
    }
    is_over
}

/// Choosing the color being tried, if there is one.
pub fn close(nesso: &mut Nesso, tx: &mut Tx) {
    if let Some(change) = nesso.picker.state.finish() {
        choose(nesso, change, tx);
    }
    nesso.picker.open = None;
}

fn choose(nesso: &mut Nesso, change: ColorChange, tx: &mut Tx) {
    // What it is about can have changed since the last frame.
    if !poll(nesso, tx) {
        send(nesso, change, tx);
    }
}

fn send(nesso: &mut Nesso, change: ColorChange, tx: &mut Tx) {
    let open = nesso.picker.open.as_ref();
    let Some(on_change) = open.and_then(|open| open.on_change.clone()) else {
        return;
    };
    let (phase, color) = match change {
        ColorChange::Move(color) => ("move", Some(color)),
        ColorChange::End(color) => ("end", color),
        ColorChange::Cancel => ("cancel", None),
    };
    let color = color.map(|color| ("color", Data::String(color)));
    let fields = [("phase", phase.into())].into_iter().chain(color);
    on_change.run(nesso, tx, fields.collect());
}

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    if nesso.picker.is_open() {
        color_picker(
            theme,
            &nesso.picker.state,
            |nesso: &mut Nesso| &mut nesso.picker.state,
            choose,
            close,
            overlays,
        );
    }
}
