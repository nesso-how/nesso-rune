//! What gives Nesso its look: the theme, the icons, and the components. It knows neither the core
//! nor the host: it receives values and reports events, and all text comes from the caller.

pub mod components;
pub mod icons;
mod options;
mod theme;

pub use rune_kit::{Kit as Theme, ScrollBar, root};
pub use theme::{
    FAMILIES, FONTS, OUTLINES, PRESETS, chosen_color, outline_color, text_on, theme, tooltips,
};
