//! What gives Nesso its look: the theme, the icons, and the components. It knows neither the core
//! nor the host: it receives values and reports events. It also has the texts of the
//! whole app, in every language.

pub mod components;
pub mod icons;
pub mod language;
mod options;
mod theme;

pub use rune_kit::{Kit as Theme, ScrollBar, root};
pub use theme::{
    FAMILIES, FONTS, OUTLINES, PRESETS, chosen_color, outline_color, text_on, theme, theme_on,
    tooltips, use_theme,
};
