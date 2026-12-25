use rune::{Color, Cursor, El, Shadow, Tx, col, el, row, text};
use rune_kit::headless::{RadioGroup, RadioItem};

use crate::Theme;

/// A theme to choose, and its colors by the names in [`use_theme`](crate::use_theme).
pub struct ThemeCard<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub color: &'a dyn Fn(&str) -> Color,
}

/// The themes, each with a small window in its own colors. `on_choose` gets the id.
pub fn theme_cards<S: 'static>(
    theme: &Theme,
    label: &str,
    cards: &[ThemeCard],
    chosen: &str,
    on_choose: impl Fn(&mut S, &str, &mut Tx) + 'static,
) -> El {
    let items = cards.iter().map(|card| {
        let edge = if card.id == chosen {
            (2.0, theme.c.bg_icon_button_contrast)
        } else {
            (1.0, theme.c.border_base)
        };
        let name = text(card.name.to_owned()).font(theme.ty.ui);
        let visual = col()
            .grow(1.0)
            .flex_basis(0.0)
            .gap(6.0)
            .radius(theme.radius.md)
            .cursor(Cursor::Pointer)
            .child(picture(card.color, edge, theme.radius.md))
            .child(name.color(theme.c.text_base).a11y_hidden());
        RadioItem::new(card.id, card.name).visual(theme.focus_ring(visual, 2.0, 4.0))
    });
    let group = RadioGroup::new("themes")
        .label(label)
        .selected_id(Some(chosen))
        .container(row().w_full().gap(12.0))
        .items(items)
        .on_select_tx(move |state, _, id, tx| on_choose(state, id, tx))
        .build();
    let title = text(label.to_owned()).font(theme.ty.ui);
    let title = title.color(theme.c.text_muted).a11y_hidden();
    col().w_full().gap(8.0).children([title, group])
}

/// Of the window: the Explorer, and beside it a text and the primary button.
fn picture(color: &dyn Fn(&str) -> Color, (width, edge): (f32, Color), radius: f32) -> El {
    // As wide as this part of what it is in.
    let part = |el: El, part: f32| el.grow(part).flex_basis(0.0);
    let bar = |name, width: f32| {
        let bar = part(el().h(4.0).radius(2.0).fill(color(name)), width);
        row().w_full().children([bar, part(el(), 1.0 - width)])
    };
    let side = col().h_full().px(6.0).py(10.0).gap(6.0);
    let side = side
        .fill(color("surface"))
        .border_sides([0.0, 1.0, 0.0, 0.0], color("border"))
        .children([bar("muted", 1.0), bar("line", 0.7)]);
    let button = el().size(32.0, 12.0).radius(4.0).fill(color("primary"));
    let main = col().h_full().px(10.0).py(12.0).gap(6.0);
    let main = main.children([bar("text", 0.6), bar("line", 0.85), button.mt(8.0)]);
    let edge = Shadow {
        spread: width,
        color: edge,
        ..Shadow::default()
    };
    let inside = row().w_full().h_full().clip_rounded(radius);
    let inside = inside
        .fill(color("background"))
        .children([part(side, 0.3), part(main, 0.7)]);
    let picture = col().w_full().h(76.0).radius(radius).box_shadow(edge);
    picture.child(inside).a11y_hidden()
}
