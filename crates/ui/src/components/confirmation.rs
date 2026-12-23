use rune::El;
use rune_kit::Dialog;

use super::dialog::fill;

/// Asks before something that is hard to take back. `extra` goes between the text and the buttons,
/// such as a checkbox. Finish it with `open`, `on_close`, and `build`.
pub fn confirmation(
    key: &str,
    title: &str,
    description: &str,
    extra: Option<El>,
    buttons: impl IntoIterator<Item = El>,
) -> Dialog {
    let dialog = Dialog::alert(key, title).description(description);
    fill(dialog, extra, buttons)
}
