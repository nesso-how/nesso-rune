//! What the window says without stopping the person, in its bottom right corner.

use rune::{Align, El, Side, TxHandler, icon, row};
use rune_kit::headless::dialog_key;
use rune_kit::{Button, ControlSize, ToastRegion};
pub use rune_kit::{Toast, ToastTimer};

use crate::{Theme, icons};

pub enum Tone {
    /// Something happened.
    Info,
    /// Something went wrong.
    Warning,
    /// Someone waits for an answer.
    Question,
}

/// It stays until the app removes it. The app can add a button to close it, with `on_close`, and
/// the time it has left, with `countdown`.
pub fn toast(
    theme: &Theme,
    key: &str,
    tone: Tone,
    title: &str,
    text: Option<&str>,
    actions: impl IntoIterator<Item = Button>,
) -> Toast {
    let (glyph, color) = match tone {
        Tone::Info => (&icons::INFO, theme.c.icon_muted),
        Tone::Warning => (&icons::TRIANGLE_ALERT, theme.c.danger.icon),
        Tone::Question => (&icons::CIRCLE_HELP, theme.c.icon_base),
    };
    let actions = actions.into_iter();
    let actions = actions.map(|action| action.control_size(ControlSize::Small).build(theme));
    let mut actions = actions.peekable();
    let toast = Toast::new(key, title)
        .wrap_title(true)
        .width(340.0)
        .lead(icon(glyph, 16.0).color(color));
    let toast = match actions.peek() {
        Some(_) => {
            let line = row().w_full().gap(6.0).flex_wrap().justify_end();
            toast.child(line.children(actions))
        }
        None => toast,
    };
    match text {
        // Rune's toast goes to a new line only between words, and a long path is one: it can also
        // after each of its folders, thanks to a space without width.
        Some(text) => {
            let parts: Vec<_> = text.split_inclusive(['/', '\\']).collect();
            toast.description(parts.join("\u{200b}"))
        }
        None => toast,
    }
}

/// Where toasts show, the first at the top. Over a dialog, with its key and the size of the window,
/// they are part of it: Rune keeps the pointer and Tab inside an open dialog.
pub fn toasts(
    theme: &Theme,
    dialog: Option<(&str, (f32, f32))>,
    toasts: impl IntoIterator<Item = Toast>,
) -> El {
    let region = ToastRegion::new()
        .pin(None, None, Some(16.0), Some(16.0))
        .gap(6.0);
    // A press on one must not reach what it covers.
    let still = || TxHandler::any(|tx| tx.live_only());
    let toasts = toasts
        .into_iter()
        .fold(region, |region, toast| {
            region.toast(toast.build(theme).on_press(still()).focusable(false))
        })
        .build(theme);
    match dialog {
        Some((key, (width, height))) => {
            // Not a layer as large as the window: a press outside the dialog wouldn't close it.
            let corner = [width, height, 0.0, 0.0];
            let toasts = toasts.anchored_rect(corner, Side::Top, Align::End, 16.0);
            toasts.anchored_margin(16.0).anchored_scope(dialog_key(key))
        }
        None => toasts,
    }
}
