//! What the window says without stopping the person, in its bottom right corner.

use rune::{El, icon, row};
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
        Some(text) => toast.description(text),
        None => toast,
    }
}

/// Where toasts show, the first at the top.
pub fn toasts(theme: &Theme, toasts: impl IntoIterator<Item = Toast>) -> El {
    let region = ToastRegion::new()
        .pin(None, None, Some(16.0), Some(16.0))
        .gap(6.0);
    toasts
        .into_iter()
        .fold(region, |region, toast| region.toast(toast.build(theme)))
        .build(theme)
}
