use rune::{El, Tx, col, text};
use rune_kit::{Collapsible, ControlSize};

use crate::{Theme, icons};

/// A block of a panel that can be closed. `detail`, such as a count, stays visible when it is.
pub fn section<S: 'static>(
    theme: &Theme,
    key: &str,
    title: &str,
    detail: &str,
    open: bool,
    on_toggle: impl Fn(&mut S, &mut Tx) + 'static,
    content: impl IntoIterator<Item = El>,
) -> El {
    let detail = text(detail.to_owned())
        .font(theme.ty.small_medium)
        .color(theme.c.text_muted);
    let section = Collapsible::new(title, open)
        .key(key)
        .ghost()
        .control_size(ControlSize::Regular)
        .arrow_start()
        .arrow_always()
        .arrow_glyph(&icons::CHEVRON_RIGHT)
        .trailing(detail)
        .on_toggle_tx(on_toggle)
        .child(col().w_full().children(content))
        .build(theme);
    col()
        .w_full()
        .pt(12.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.c.border_base)
        .child(section)
}
