//! The center of the window, where a plugin shows the open project.

use crate::{components, details, graph, plugins, window::Nesso};
use nesso_host::View;
use nesso_ui::components::scene::{FIELD, Picture, field_over};
use nesso_ui::components::text_field::characters_left_over;
use nesso_ui::components::{icon_button::icon_button, tabs};
use nesso_ui::{ScrollBar, Theme, icons, t};
use rune::{El, ScrollSpec, Tx, col, el};
use rune_psychoscript::Data;
use serde_json::json;

/// Creates it without a name, with the cursor where the name goes.
fn new_concept(nesso: &mut Nesso, tx: &mut Tx) {
    let project = nesso.explorer.open.clone();
    let params = json!({ "name": "", "project": project });
    let Some(answer) = nesso.run("concept.create", params) else {
        return;
    };
    details::go(nesso, project, answer["id"].as_str().map(str::to_owned));
    details::rename(nesso, tx);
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
    let chosen = |view: &&View| nesso.view.as_ref() == Some(&view.id);
    let mut views = nesso.plugins.views();
    let first = nesso.plugins.views().next();
    views.find(chosen).or(first)
}

/// The views to choose from, if there are several.
pub fn tabs(nesso: &Nesso, theme: &'static Theme) -> Option<El> {
    let shown = &shown(nesso)?.id;
    let (ids, labels): (Vec<_>, Vec<_>) = nesso
        .plugins
        .views()
        .map(|view| (view.id.clone(), view.label.clone()))
        .unzip();
    let at = ids.iter().position(|id| id == shown)?;
    let choose = move |nesso: &mut Nesso, i: usize, tx: &mut Tx| {
        nesso.view = Some(ids[i].clone());
        if !tx.by_keys() {
            // The keys are for the view, as after a click on it.
            tx.blur();
        }
    };
    (labels.len() > 1).then(|| tabs::tabs(theme, t!("views"), &labels, at, choose))
}

/// All of what the center shows, with nothing selected, and the label of it. The error says why it
/// can't be a picture.
pub fn picture(nesso: &Nesso, theme: &'static Theme) -> Result<(String, Picture), String> {
    let is_graph = nesso.explorer.open.is_none();
    let no_picture = || t!("error.no-picture").to_owned();
    let (label, layers) = if is_graph {
        let layers = graph::layers(&nesso.graph, theme, &[], None, None);
        (t!("graph").to_owned(), layers)
    } else {
        let view = shown(nesso).ok_or_else(no_picture)?;
        let layers = plugins::layers(nesso, theme, view)?;
        (view.label.clone(), layers.ok_or_else(no_picture)?)
    };
    let picture = Picture::new(theme, layers).ok_or_else(|| {
        if is_graph && !nesso.details.concepts.is_empty() {
            t!("error.all-hidden")
        } else {
            t!("error.nothing-to-save")
        }
    })?;
    if !picture.fits() {
        return Err(no_picture());
    }
    Ok((label, picture))
}

/// The open project as a plugin shows it, or why it can't.
pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) -> Option<El> {
    let view = shown(nesso)?;
    let drawn = plugins::draw(nesso, theme, &view.id, &view.label, &nesso.details.selected)?;
    // As tall as the center, so that only what is taller scrolls. Another project or view starts from the top.
    let content = col()
        .key(format!("{} {}", nesso.explorer.open.as_ref()?, view.id))
        .w_full();
    let content = content.scroll(ScrollSpec::default());
    let content = content.child(drawn.grow(1.0)).scroll_bar(theme);
    let field = details::name_on_view(nesso).and_then(|(id, name, field)| {
        let id = components::scene::scene_id(&Data::String(id.to_string()))?;
        let field = field_over(&nesso.camera, &id, name, field);
        if field.is_none() {
            // The view doesn't show that concept.
            nesso.handle.update(details::rename_in_panel);
        }
        let limit = nesso.details.name_limit();
        overlays.extend(characters_left_over(theme, FIELD, name, limit));
        Some(field?.key(details::NAME_ON_VIEW))
    });
    // Always inside another, or the scene would start again whenever the field opens.
    Some(el().w_full().h_full().child(content).children(field))
}
