use rune::{El, col, text};

pub use rune_kit::TextInput;

use crate::Theme;

/// A text input as wide as its panel, under its label.
pub fn text_field(theme: &Theme, label: &str, input: TextInput) -> El {
    field(theme, label, input.label(label).width(None).build(theme))
}

/// Anything under a label. Screen readers skip the label, so `content` needs the same name.
pub fn field(theme: &Theme, label: &str, content: El) -> El {
    let title = text(label.to_owned())
        .font(theme.ty.ui.lh(16.0))
        .color(theme.c.text_muted)
        .a11y_hidden();
    col().w_full().gap(6.0).child(title).child(content)
}
