use rune::{El, row, text};

use crate::Theme;

/// The top of a panel. Its height never changes, so what is below never shifts.
pub fn panel_header(
    theme: &Theme,
    title: impl Into<String>,
    actions: impl IntoIterator<Item = El>,
) -> El {
    let title = text(title.into())
        .role("heading")
        .font(theme.ty.ui)
        .color(theme.c.text_base);
    row()
        .w_full()
        .h(40.0)
        .pl(20.0)
        .pr(14.0)
        .gap(12.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.c.border_base)
        .child(title.grow(1.0).shrink().min_w(0.0).truncate())
        .child(row().gap(2.0).children(actions))
}
