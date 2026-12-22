use rune::{El, col, text};

pub use rune_kit::TextInput;

use crate::Theme;

/// A text input as wide as its panel, under its label.
pub fn text_field(theme: &Theme, label: &str, input: TextInput) -> El {
    let title = text(label.to_owned())
        .font(theme.ty.ui.lh(16.0))
        .color(theme.c.text_muted)
        .a11y_hidden();
    let input = input.label(label).width(None).build(theme);
    col().w_full().gap(6.0).child(title).child(input)
}
