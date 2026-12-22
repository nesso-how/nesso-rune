use rune::{El, col, row};
use rune_kit::Dialog;

/// Asks before something that is hard to take back. `extra` goes between the text and the buttons,
/// such as a checkbox. Finish it with `open`, `on_close`, and `build`.
pub fn confirmation(
    key: &str,
    title: &str,
    description: &str,
    extra: Option<El>,
    buttons: impl IntoIterator<Item = El>,
) -> Dialog {
    let buttons = row().w_full().gap(8.0).justify_end().children(buttons);
    Dialog::alert(key, title)
        .description(description)
        .width(400.0)
        .fit()
        .close_button(false)
        .body_padded(true)
        .child(col().w_full().gap(20.0).children(extra).child(buttons))
}
