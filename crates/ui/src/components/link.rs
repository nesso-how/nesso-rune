pub use rune_kit::Link;
use rune_kit::{LinkUnderline, LinkVariant};

use crate::Theme;

/// A small action next to what it changes, for when a button would stand out too much.
pub fn link(theme: &Theme, label: &str) -> Link {
    Link::new(label)
        .variant(LinkVariant::Muted)
        .underline(LinkUnderline::Always)
        .font(theme.ty.small_medium)
}
