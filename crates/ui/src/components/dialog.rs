use rune::{El, col, row};
use rune_kit::Dialog;

/// A title, whatever the dialog is about, and its buttons. Finish it with `open`, `on_close`, and
/// `build`.
pub fn dialog(key: &str, title: &str, body: El, buttons: impl IntoIterator<Item = El>) -> Dialog {
    fill(Dialog::new(key, title), Some(body), buttons)
}

pub(super) fn fill(
    dialog: Dialog,
    body: Option<El>,
    buttons: impl IntoIterator<Item = El>,
) -> Dialog {
    let buttons = row().w_full().gap(8.0).justify_end().children(buttons);
    dialog
        .width(400.0)
        .fit()
        .close_button(false)
        .body_padded(true)
        .child(col().w_full().gap(20.0).children(body).child(buttons))
}
