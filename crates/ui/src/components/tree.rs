use rune::{Color, El, row};
use rune_kit::TreeStyle;

pub use rune_kit::{Tree, TreeItem, TreeModel, TreeRow};

use crate::Theme;

/// What a row shows besides its [`TreeItem`].
pub struct RowExtras {
    /// It is the one open in the window. Rune Kit's tree knows only the row the arrows are on.
    pub current: bool,
    /// A button at the end, shown while the pointer is on the row.
    pub action: Option<El>,
    /// Shows the button in any case, such as while its menu is open.
    pub action_shown: bool,
}

/// Rune Kit's tree with Nesso's look. `key` is the key of its model. It fills the height of the
/// column it is in, and scrolls.
pub fn tree<S: 'static, T: 'static>(
    theme: &'static Theme,
    key: &'static str,
    tree: Tree<S, T>,
    state: &S,
    extras: impl Fn(&S, &T, &TreeRow) -> RowExtras + 'static,
) -> El {
    let c = &theme.c;
    let mut style = TreeStyle::from_kit(theme).gap(4.0);
    (style.row_height, style.indent, style.padding, style.guides) = (36.0, 0.0, 10.0, false);
    style.selected = Color::TRANSPARENT;
    tree.style(style)
        .row_el(move |state, data, tree_row, mut el| {
            if tree_row.is_editing() {
                return el;
            }
            let extras = extras(state, data, tree_row);
            if extras.current {
                el = el.fill(c.pressed).current(rune::Current::True);
            } else if tree_row.cursor {
                el = el.hover(c.hover);
            }
            if tree_row.cursor {
                el = el.focus_ring_for(key, 2.0, -2.0, c.border_focus);
            }
            let Some(action) = extras.action else {
                return el;
            };
            // The keyboard opens the same menu from the row, so Tab skips the button.
            let action = action
                .focusable(false)
                .no_focus_ring()
                .preserve_focus_on_press(true)
                .a11y_hidden();
            let rest = if extras.action_shown { 1.0 } else { 0.0 };
            el.pr(4.0)
                .hover_group_pointer()
                .child(row().group_opacity(rest, 1.0).child(action))
        })
        .build(state, theme)
        .grow(1.0)
        .min_h(0.0)
        .no_focus_ring()
}
