use rune::El;

pub use rune_kit::TextArea;

use super::text_field::field;
use crate::Theme;

/// A text of several lines under its label. It grows with the text, up to a height, then scrolls.
/// Return starts a new line, and Tab leaves it.
pub fn text_area(theme: &Theme, label: &str, input: TextArea) -> El {
    let input = input
        .label(label)
        .width(None)
        .rows(4)
        .max_height(320.0)
        .scroll_bar(true)
        .return_inserts_newline(true)
        .indent_with_tab(false);
    field(theme, label, input.build(theme))
}
