//! Rune Kit's button. `Submit` is the primary action, `Outline` a secondary one, and `Ghost` one
//! that shouldn't stand out.

use crate::Theme;
use rune::{El, col, row, text};
pub use rune_kit::{Button, ButtonVariant};

/// The button with this label, followed by the key that presses it, and with a second line under
/// them. Both can be missing.
pub fn detailed(
    theme: &Theme,
    button: Button,
    label: &str,
    key: Option<&str>,
    detail: Option<&str>,
) -> El {
    let small = theme.ty.small;
    let (label, key) = (label.to_owned(), key.map(str::to_owned));
    let under = detail.map(str::to_owned);
    let button = button.label_with(move |font, ink| {
        let faint = |words: String| text(words).font(small).color(ink.alpha(ink.a * 0.65));
        let label = text(label).font(font).color(ink);
        let line = row().gap(8.0).center_y().justify_between().w_full();
        let line = line.child(label).children(key.map(faint));
        col().gap(1.0).child(line).children(under.map(faint))
    });
    let button = button.build(theme);
    match detail {
        Some(detail) => button.h(46.0).description(detail),
        None => button,
    }
}
