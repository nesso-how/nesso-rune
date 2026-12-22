use rune::{El, row, text};
use rune_kit::{Button, Toast, ToastRegion};

use crate::Theme;

/// Says what just happened, with a way to take it back. The app decides when it closes.
pub fn toast(theme: &Theme, key: &str, message: &str, undo: Button) -> El {
    let message = text(message.to_owned())
        .font(theme.ty.ui)
        .color(theme.c.text_base)
        .wrap()
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let body = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(message)
        .child(undo.build(theme));
    Toast::custom(key, body).build(theme)
}

/// Where toasts show: at the bottom, in the middle.
pub fn toasts(theme: &Theme, toasts: impl IntoIterator<Item = El>) -> El {
    let region = ToastRegion::new().pin(Some(0.0), None, Some(0.0), Some(24.0));
    toasts
        .into_iter()
        .fold(region, ToastRegion::toast)
        .build(theme)
        .items_center()
}
