use rune::{Align, El, Side, TextEdit, col, text};

pub use rune_kit::TextInput;

use crate::{Theme, plural, t};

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

/// How many characters are left in a field with a limit, once they are few: goes under it.
pub fn characters_left(theme: &Theme, written: &str, limit: usize) -> Option<El> {
    let left = limit.saturating_sub(written.chars().count());
    let (words, ink) = match left {
        0 => (t!("limit.reached", limit = limit), theme.c.text_base),
        1..=10 => (plural!("limit.left", left), theme.c.text_muted),
        _ => return None,
    };
    let words = text(words).font(theme.ty.small).color(ink).wrap();
    Some(words.role("status"))
}

/// The same at the end of the line of the label, only while someone writes. It moves nothing: a
/// click elsewhere takes it away, and what is clicked must stay where it is.
pub fn characters_left_beside(theme: &Theme, edit: &TextEdit, limit: usize) -> Option<El> {
    let words = characters_left(theme, &edit.text, limit).filter(|_| edit.focused)?;
    Some(words.pin(None, Some(0.0), Some(2.0), None))
}

/// The same in a box of its own, for a field with nothing under it to move: goes in the overlays.
/// `field` is the key of the field.
pub fn characters_left_over(theme: &Theme, field: &str, written: &str, limit: usize) -> Option<El> {
    let words = characters_left(theme, written, limit)?;
    let under = col().px(8.0).py(4.0).radius(theme.radius.sm);
    let under = under.fill(theme.c.layer_01).child(words);
    let under = under.border(1.0, theme.c.border_base);
    Some(
        under
            .anchored(field, Side::Bottom, Align::Center, 4.0)
            .anchored_unscaled(),
    )
}
