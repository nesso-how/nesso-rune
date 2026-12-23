use rune::Icon;
use rune_kit::{IconButton, IconButtonVariant};

/// A button with only an icon. `label` is its tooltip, and its name for screen readers.
pub fn icon_button(icon: &'static Icon, label: impl Into<String>) -> IconButton {
    IconButton::new(icon)
        .variant(IconButtonVariant::GhostMuted)
        .help(label)
}

/// The same, for something that is on or off, or neither, as when it is on only for some of the
/// things selected: then it has an edge.
pub fn toggle_button(
    icon: &'static Icon,
    label: impl Into<String>,
    pressed: Option<bool>,
) -> IconButton {
    let button = icon_button(icon, label).pressed(pressed == Some(true));
    match pressed {
        Some(_) => button,
        None => button.variant(IconButtonVariant::Outline),
    }
}
