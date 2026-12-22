use rune::{El, el, row, text};

use crate::Theme;

/// The window's title bar is as tall as the headers, which take its place.
pub const HEIGHT: f32 = 40.0;

/// The top of a panel. Its height never changes, so what is below never shifts. The title can be
/// empty.
pub fn panel_header(
    theme: &Theme,
    title: impl Into<String>,
    actions: impl IntoIterator<Item = El>,
) -> El {
    let title = title.into();
    let title = if title.is_empty() {
        el()
    } else {
        text(title)
            .role("heading")
            .font(theme.ty.ui)
            .color(theme.c.text_base)
            .truncate()
    };
    row()
        .w_full()
        .h(HEIGHT)
        .pl(20.0)
        .pr(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.c.border_base)
        .child(title.grow(1.0).shrink().min_w(0.0))
        .child(row().gap(2.0).children(actions))
}

/// A panel header at the top of the window, in place of its title bar: it moves the window, and
/// leaves `start` and `end` points to the system's own buttons.
pub fn window_header(
    theme: &Theme,
    (start, end): (f32, f32),
    title: impl Into<String>,
    actions: impl IntoIterator<Item = El>,
) -> El {
    row()
        .w_full()
        .pl(start)
        .pr(end)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.c.border_base)
        .window_drag()
        .child(
            panel_header(theme, title, actions)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}
