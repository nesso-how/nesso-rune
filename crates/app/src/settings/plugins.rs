//! The page of the plugins, each with a switch. One in a folder can also be removed.

use super::choose;
use crate::{
    backups::in_home,
    messages::{About, explain},
    plugins::icon,
    window::Nesso,
};
use nesso_host::About as Plugin;
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::settings::{heading, rows, setting_with, with_icon};
use nesso_ui::components::switch::switch;
use nesso_ui::{Theme, icons, t};
use rune::{El, col, text};
use serde_json::{Value as Json, json};

pub fn page(nesso: &Nesso, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let choices = &nesso.settings.choices;
    let about = &nesso.plugins.about;
    // Agreed to once the command had given up, so nothing has loaded them yet.
    let others = choices.folders.keys();
    let others = others.filter(|id| about.iter().all(|plugin| plugin.id != **id));
    let others = others.map(|id| Plugin {
        id: id.clone(),
        label: id.clone(),
        description: None,
        icon: None,
        in_folder: true,
    });
    let others: Vec<_> = others.collect();
    let plugins = about.iter().chain(&others).map(|plugin| {
        let (id, is_on) = (plugin.id.clone(), !choices.off.contains(&plugin.id));
        let folder = choices.folders.get(&id).filter(|_| plugin.in_folder);
        let in_folder = folder.is_some();
        let control = switch(theme, &plugin.label, is_on, move |nesso, _| {
            // One that isn't in the file is on.
            let value = if is_on { json!(false) } else { Json::Null };
            let value = if in_folder {
                json!({ "on": value })
            } else {
                value
            };
            choose(nesso, "plugins", json!({ id.as_str(): value }));
        });
        let problem = nesso.plugins.refusal(&plugin.id);
        let problem = problem.map(|problem| explain(problem, About::Document));
        let does = problem.or_else(|| plugin.description.clone());
        let row = |more: &str, control| {
            let row = setting_with(theme, &plugin.label, more, control);
            with_icon(theme, icon(plugin.icon), row)
        };
        let mut more = does.unwrap_or_default();
        let Some(folder) = folder else {
            return row(&more, control);
        };
        let id = plugin.id.clone();
        let remove =
            icon_button(&icons::X, t!("plugins.remove")).on_press(move |nesso: &mut Nesso| {
                choose(nesso, "plugins", json!({ id.as_str(): Json::Null }));
            });
        // Without it, once this row goes the keyboard would be on the button of the next one.
        let remove = remove.build(theme).key(format!("remove-{}", plugin.id));
        let remove = remove.label(t!("plugins.remove-one", name = plugin.label));
        let folder = in_home(&folder.folder);
        // Some problems already tell it.
        if !more.contains(&folder) {
            more = [more, folder].join("\n");
        }
        let both = rune::row().gap(6.0).center_y();
        row(&more, both.children([control, remove]))
    });
    let what = text(t!("settings.plugins-off")).font(theme.ty.ui).wrap();
    let title = heading(theme, t!("settings.plugins"));
    let title = col().gap(8.0).child(title);
    let title = title.child(what.color(theme.c.text_muted));
    col().children([title, rows(theme, plugins)])
}
