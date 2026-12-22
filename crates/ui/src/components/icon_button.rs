use rune::Icon;
use rune_kit::{IconButton, IconButtonVariant};

/// A button with only an icon. `label` is its tooltip, and its name for screen readers.
pub fn icon_button(icon: &'static Icon, label: impl Into<String>) -> IconButton {
    IconButton::new(icon)
        .variant(IconButtonVariant::GhostMuted)
        .help(label)
}
