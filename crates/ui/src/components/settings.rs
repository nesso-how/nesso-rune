use rune::{Cursor, El, Icon, ScrollSpec, TextStyle, Tx, col, icon, row, spacer, text};
use rune_kit::Dialog;

use super::icon_button::icon_button;
use super::list_row::ListRow;
use crate::{Theme, icons};

/// The pages of the settings.
pub struct Pages<'a> {
    pub key: &'a str,
    pub title: &'a str,
    /// The icon and the name of each. The last one stays at the bottom of the list.
    pub names: &'a [(&'static Icon, &'a str)],
    pub shown: usize,
    /// The name of the button that closes them.
    pub close: &'a str,
}

/// A dialog with the list of its pages beside the one shown. Finish it with `open`, `focus_return`,
/// and `build`.
pub fn settings<S: 'static>(
    theme: &Theme,
    pages: &Pages,
    on_choose: impl Fn(&mut S, usize) + Clone + 'static,
    on_close: fn(&mut S, &mut Tx),
    content: El,
) -> Dialog {
    let title = text(pages.title.to_owned()).font(TextStyle::new(13.0, 500.0).lh(19.0));
    let title = title.color(theme.c.text_base).px(8.0).pb(8.0);
    let mut rows = pages.names.iter().enumerate().map(|(page, (glyph, name))| {
        let on_choose = on_choose.clone();
        ListRow::new(*name)
            .leading(icon(*glyph, 16.0).color(theme.c.icon_muted))
            .selected(page == pages.shown)
            .on_press(move |state: &mut S| on_choose(state, page))
            .build(theme)
    });
    let last = rows.next_back();
    let list = col()
        .w(172.0)
        .h_full()
        .px(8.0)
        .py(16.0)
        .gap(2.0)
        .fill(theme.c.bg_deep)
        .border_sides([0.0, 1.0, 0.0, 0.0], theme.c.border_base)
        .child(title)
        .children(rows)
        .child(spacer())
        .children(last);
    #[cfg(windows)]
    let list = list.scroll(ScrollSpec::default());
    let page = col()
        // Another page starts from its top.
        .key(pages.names[pages.shown].1.to_owned())
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .scroll(ScrollSpec::default())
        .child(content.w_full().px(24.0).pt(20.0).pb(24.0));
    let close = icon_button(&icons::X, pages.close).on_press(on_close);
    let close = close.build(theme).pin(None, Some(12.0), Some(12.0), None);
    let all = row().w_full().h_full().clip_rounded(16.0);
    let dialog = Dialog::new(pages.key, pages.title);
    // Rune draws the Windows caption buttons over the modal layer.
    #[cfg(windows)]
    let dialog = dialog.layer_margin(super::panel_header::HEIGHT);
    dialog
        .width(700.0)
        .height(520.0)
        .header(false)
        .body_scrollable(false)
        .on_close_tx(on_close)
        .child(all.children([list, page, close]))
}

/// The name of a page, over what is in it.
pub fn heading(theme: &Theme, title: &str) -> El {
    let title = text(title.to_owned()).font(TextStyle::new(16.0, 500.0).lh(24.0));
    title.color(theme.c.text_base).role("heading")
}

/// Rows one under the other, with a line between them.
pub fn rows(theme: &Theme, rows: impl IntoIterator<Item = El>) -> El {
    let line = |(i, row): (usize, El)| match i {
        0 => row,
        _ => {
            let line = col().w_full().child(row);
            line.border_sides([1.0, 0.0, 0.0, 0.0], theme.c.border_base)
        }
    };
    col()
        .w_full()
        .children(rows.into_iter().enumerate().map(line))
}

/// What is set and, at its end, the control that sets it, which needs the same name.
pub fn setting(theme: &Theme, name: &str, control: El) -> El {
    let name = text(name.to_owned()).font(theme.ty.ui);
    let name = name.color(theme.c.text_base).truncate().a11y_hidden();
    line().child(name.grow(1.0).shrink()).child(control)
}

/// The same, with a line under the name that says more about it.
pub fn setting_with(theme: &Theme, name: &str, more: &str, control: El) -> El {
    let line_of = |words: &str, font| text(words.to_owned()).font(font).wrap();
    let name = line_of(name, theme.ty.ui).color(theme.c.text_base);
    let more = line_of(more, theme.ty.small).wrap_anywhere();
    let more = more.color(theme.c.text_muted);
    let both = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .children([name.a11y_hidden(), more]);
    line().gap(16.0).child(both).child(control)
}

/// One of these rows, after the icon of what it is about.
pub fn with_icon(theme: &Theme, glyph: &'static Icon, setting: El) -> El {
    let glyph = icon(glyph, 16.0).color(theme.c.icon_muted);
    let line = row().w_full().gap(12.0).center_y().child(glyph);
    line.child(setting.grow(1.0).shrink().min_w(0.0))
}

/// Opens something outside Nesso, which `place` tells.
pub fn outside_link<S: 'static>(
    theme: &Theme,
    name: &str,
    place: &str,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let title = text(name.to_owned()).font(theme.ty.ui);
    let muted = |el: El| el.color(theme.c.text_muted).group_color(theme.c.text_base);
    let row = line()
        .role("link")
        .label(format!("{name}: {place}"))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .press_on_return()
        .hover_group()
        .radius(theme.radius.sm)
        .on_press(on_press)
        .child(title.color(theme.c.text_base).grow(1.0).a11y_hidden())
        .child(muted(text(place.to_owned()).font(theme.ty.ui)).a11y_hidden())
        .child(muted(icon(&icons::EXTERNAL_LINK, 13.0)).a11y_hidden());
    theme.focus_ring(row, 2.0, 2.0)
}

fn line() -> El {
    row().w_full().min_h(44.0).py(7.0).gap(6.0).center_y()
}
