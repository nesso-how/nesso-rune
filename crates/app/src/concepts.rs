//! The concepts of the open project, as a list until the map is there.

use crate::{details, explorer::name, window::Nesso};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::list_row::ListRow;
use nesso_ui::{ScrollBar, Theme, icons};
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
    tx.focus_when_shown(details::NAME, false);
}

/// What the header has at its end.
pub fn action(theme: &'static Theme) -> El {
    let button = icon_button(&icons::PLUS, "New concept");
    button.on_press(new_concept).build(theme)
}

pub fn view(nesso: &Nesso, theme: &'static Theme) -> El {
    let details = &nesso.details;
    if details.concepts.is_empty() {
        let new = Button::new("New concept")
            .variant(ButtonVariant::Submit)
            .icon(&icons::PLUS)
            .on_press(new_concept);
        let text = "Add the first idea you want to remember, and say it in your own words.";
        return empty_state(theme, "No concepts yet", text, Some(new.build(theme)));
    }
    let rows = details.concepts.iter().map(|concept| {
        let id = concept.id.to_string();
        ListRow::new(name(concept))
            .key(&*id)
            .selected(details.selected.as_ref() == Some(&id))
            .on_press(move |nesso: &mut Nesso| {
                details::go(nesso, nesso.explorer.open.clone(), Some(id.clone()));
            })
            .build(theme)
    });
    col()
        .role("list")
        .label("Concepts")
        .w_full()
        .px(8.0)
        .py(12.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .children(rows)
        .scroll_bar(theme)
}
