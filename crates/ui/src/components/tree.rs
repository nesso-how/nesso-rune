use rune::{Color, DragPayload, El, Tx, el, row};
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
    /// A row is being dragged, so only `mark` shows where the pointer is.
    pub dragging: bool,
    /// What is being dragged would go here.
    pub mark: Option<DropMark>,
    /// What follows the pointer when the row is dragged.
    pub label: String,
}

#[derive(Clone, Copy)]
pub enum DropMark {
    Above,
    Below,
    Into,
}

/// What happens to a row being dragged. The app keeps its id, and decides where it can go.
pub enum Drag<'a> {
    Start(&'a str),
    /// It is over this row, and whether over its lower half; or over none.
    Over(Option<(&'a str, bool)>),
    /// It is dropped on this half of `over`. Nothing may have said before that it was there.
    Drop {
        row: &'a str,
        over: &'a str,
        lower: bool,
    },
    /// Dropped or not.
    End,
}

/// What makes a row draggable: give it to [`Tree::on_drag_payload`].
pub fn dragged(row: &str) -> DragPayload {
    DragPayload::new(row.to_owned())
}

/// Rune Kit's tree with Nesso's look. `key` is the key of its model. It fills the height of the
/// column it is in, and scrolls.
pub fn tree<S: 'static, T: 'static>(
    theme: &'static Theme,
    key: &'static str,
    tree: Tree<S, T>,
    state: &S,
    extras: impl Fn(&S, &T, &TreeRow) -> RowExtras + 'static,
    on_drag: fn(&mut S, Drag, &mut Tx),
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
            if extras.dragging {
                el = el.hover(Color::TRANSPARENT);
            }
            if tree_row.cursor {
                el = el.focus_ring_for(key, 2.0, -2.0, c.border_focus);
            }
            el = el
                .drag_preview_label(extras.label)
                .on_payload_drag_start(move |state, payload, tx| {
                    if let Some(row) = payload.downcast_ref::<String>() {
                        on_drag(state, Drag::Start(row), tx);
                    }
                })
                .on_payload_drag_end(move |state, _, tx| on_drag(state, Drag::End, tx))
                .children([false, true].map(|lower| half(tree_row.id, lower, on_drag)))
                .children(
                    extras
                        .mark
                        .map(|mark| drop_mark(mark, c.border_focus).key("mark")),
                );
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
            let hovered = if extras.dragging { rest } else { 1.0 };
            el.pr(4.0)
                .hover_group_pointer()
                .child(row().group_opacity(rest, hovered).child(action))
        })
        .build(state, theme)
        .grow(1.0)
        .min_h(0.0)
        .no_focus_ring()
}

/// Half of a row, where another can be dropped.
fn half<S: 'static>(row: &str, lower: bool, on_drag: fn(&mut S, Drag, &mut Tx)) -> El {
    let over = row.to_owned();
    let dropped_on = over.clone();
    let (top, bottom) = if lower { (0.5, 0.0) } else { (0.0, 0.5) };
    el().pin_frac(Some(0.0), Some(top), Some(0.0), Some(bottom))
        .accepts_payload(|_: &S, payload| payload.is::<String>())
        .on_payload_hover(move |state, hover, tx| {
            let over = (!hover.left()).then_some((&*over, lower));
            on_drag(state, Drag::Over(over), tx);
        })
        .on_payload_drop(move |state, payload, _, tx| {
            if let Some(row) = payload.downcast_ref::<String>() {
                let over = &dropped_on;
                on_drag(state, Drag::Drop { row, over, lower }, tx);
            }
        })
}

fn drop_mark(mark: DropMark, color: Color) -> El {
    let line = el().h(2.0).fill(color).radius(1.0);
    match mark {
        DropMark::Above => line.pin(Some(4.0), Some(0.0), Some(4.0), None),
        DropMark::Below => line.pin(Some(4.0), None, Some(4.0), Some(0.0)),
        DropMark::Into => el()
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .radius(6.0)
            .outline(2.0, -2.0, color),
    }
}
