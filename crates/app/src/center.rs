//! The center of the window, where a plugin shows the open project.

use crate::{details, plugins, window::Nesso};
use nesso_host::View;
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::{ScrollBar, Theme, icons, t};
use rune::{El, ScrollSpec, Tx, col};
use serde_json::json;

/// Creates it without a name, with the cursor where the name goes.
fn new_concept(nesso: &mut Nesso, tx: &mut Tx) {
    let project = nesso.explorer.open.clone();
    let params = json!({ "name": "", "project": project });
    let Some(answer) = nesso.run("concept.create", params) else {
        return;
    };
    details::go(nesso, project, answer["id"].as_str().map(str::to_owned));
    details::write_in(nesso, details::NAME, tx);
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
        step(&icons::UNDO, t!("undo"), "Mod+Z", "history.undo", undo),
        step(
            &icons::REDO,
            t!("redo"),
            "Mod+Shift+Z",
            "history.redo",
            redo,
        ),
    ];
    if nesso.explorer.open.is_some() {
        let button = icon_button(&icons::PLUS, t!("new-concept"));
        actions.push(button.on_press(new_concept).build(theme));
    }
    actions
}

/// The view that shows the open project, if there is one.
pub fn shown(nesso: &Nesso) -> Option<&View> {
    nesso.explorer.open.as_ref()?;
    nesso.plugins.views().next()
}

/// The open project as a plugin shows it, or why it can't.
pub fn view(nesso: &Nesso, theme: &'static Theme) -> Option<El> {
    let view = shown(nesso)?;
    let drawn = plugins::draw(nesso, theme, &view.id, &view.label, &nesso.details.selected)?;
    // As tall as the center, so that only what is taller scrolls. Another project starts from the top.
    let content = col().key(nesso.explorer.open.as_ref()?).w_full();
    let content = content.scroll(ScrollSpec::default());
    let content = content.child(drawn.grow(1.0));
    Some(content.scroll_bar(theme))
}
