//! The center of the window, where a plugin shows the open project.

use crate::{details, window::Nesso, window::Phase};
use nesso_ui::components::button::Button;
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::{Theme, icons, theme};
use rune::{El, Tx};
use serde_json::json;

/// Creates it without a name, with the cursor where the name goes.
fn new_concept(nesso: &mut Nesso, tx: &mut Tx) {
    let project = nesso.explorer.open.clone();
    let params = json!({ "name": "", "project": project });
    let Some(answer) = nesso.run("concept.create", params) else {
        return;
    };
    details::go(nesso, project, answer["id"].as_str().map(str::to_owned));
    tx.focus_when_shown(details::NAME, false);
}

/// What the header has at its end.
pub fn actions(nesso: &Nesso, theme: &'static Theme) -> Vec<El> {
    let document = nesso.document();
    let undo = document.is_some_and(|document| document.next_undo().is_some());
    let redo = document.is_some_and(|document| document.next_redo().is_some());
    let step = |icon, label, shortcut, command, enabled: bool| {
        icon_button(icon, label)
            .shortcut(shortcut)
            .disabled(!enabled)
            .on_press(move |nesso: &mut Nesso| drop(nesso.run(command, json!({}))))
            .build(theme)
    };
    let mut actions = vec![
        step(&icons::UNDO, "Undo", "Mod+Z", "history.undo", undo),
        step(&icons::REDO, "Redo", "Mod+Shift+Z", "history.redo", redo),
    ];
    if nesso.explorer.open.is_some() {
        let button = icon_button(&icons::PLUS, "New concept");
        actions.push(button.on_press(new_concept).build(theme));
    }
    actions
}

/// The open project as a plugin shows it, or why it can't.
pub fn view(nesso: &Nesso, dark: bool) -> Option<El> {
    let (Phase::Open(storage), Some(project)) = (&nesso.phase, &nesso.explorer.open) else {
        return None;
    };
    let view = nesso.plugins.views().next()?;
    let selected = nesso.details.selected.as_deref();
    let drawn = nesso
        .plugins
        .view::<Nesso>(&view.id, project, selected, dark, storage);
    Some(drawn.unwrap_or_else(|problem| {
        let id = view.id.clone();
        let retry = Button::new("Try again")
            .on_press(move |nesso: &mut Nesso, _: &mut Tx| nesso.plugins.retry(&id));
        let title = format!("{} has stopped", view.label);
        let retry = retry.build(theme(dark));
        empty_state(theme(dark), &title, &problem, Some(retry))
    }))
}
