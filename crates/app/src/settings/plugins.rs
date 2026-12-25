//! The page of the plugins, each with a switch.

use super::choose;
use crate::window::Nesso;
use nesso_ui::components::settings::{heading, rows, setting_with};
use nesso_ui::components::switch::switch;
use nesso_ui::{Theme, t};
use rune::{El, col, text};
use serde_json::{Value as Json, json};

pub fn page(nesso: &Nesso, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let off = &nesso.settings.choices.off;
    let plugins = nesso.plugins.about.iter().map(|plugin| {
        let (id, is_on) = (plugin.id.clone(), !off.contains(&plugin.id));
        let control = switch(theme, &plugin.label, is_on, move |nesso, _| {
            // One that isn't in the file is on.
            let value = if is_on { json!(false) } else { Json::Null };
            choose(nesso, "plugins", json!({ id.as_str(): value }));
        });
        let does = plugin.description.as_deref().unwrap_or_default();
        setting_with(theme, &plugin.label, does, control)
    });
    let what = text(t!("settings.plugins-off")).font(theme.ty.ui).wrap();
    let title = heading(theme, t!("settings.plugins"));
    let title = col().gap(8.0).child(title);
    let title = title.child(what.color(theme.c.text_muted));
    col().children([title, rows(theme, plugins)])
}
