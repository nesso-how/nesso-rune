use rune::{El, IntoPressHandler, el, row, text};
use rune_kit::{Link, LinkVariant};

use crate::{Theme, icons};

/// The window's title bar is as tall as the headers, which take its place.
pub const HEIGHT: f32 = 40.0;
const END_PADDING: f32 = 14.0;

/// A header's title that goes back to what it names.
pub fn back<M>(theme: &Theme, label: &str, on_press: impl IntoPressHandler<M>) -> El {
    let link = Link::new(label)
        .variant(LinkVariant::Neutral)
        .leading_icon(&icons::CHEVRON_LEFT)
        .truncate();
    row().child(link.on_press(on_press).build(theme))
}

/// A header's title as text. It can be empty.
pub fn title(theme: &Theme, title: &str) -> El {
    if title.is_empty() {
        return el();
    }
    text(title.to_owned())
        .role("heading")
        .font(theme.ty.ui)
        .color(theme.c.text_base)
        .truncate()
}

/// A header's title after a button, whose icon is where the title would start.
pub fn after_button(button: El, title: El) -> El {
    let title = title.shrink().min_w(0.0);
    row()
        .gap(6.0)
        .center_y()
        .ml(-7.0)
        .child(button)
        .child(title)
}

/// The top of a panel. Its height never changes, so what is below never shifts.
pub fn panel_header(theme: &Theme, title: El, actions: impl IntoIterator<Item = El>) -> El {
    row()
        .w_full()
        .h(HEIGHT)
        .pl(20.0)
        .pr(END_PADDING)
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
    title: El,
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
        .children((cfg!(windows) && end > 0.0).then(|| {
            // The separator takes no space from the title or actions.
            el().key("caption-divider")
                .size(1.0, 18.0)
                .fill(theme.c.border_muted)
                .pin(
                    None,
                    Some((HEIGHT - 18.0) / 2.0),
                    Some(end + (END_PADDING - 1.0) / 2.0),
                    None,
                )
        }))
}
