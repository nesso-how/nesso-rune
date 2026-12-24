//! The color picker, and buttons like the one that opens it.

use nesso_ui::components::color_picker::{
    ColorChange, ColorState, MIXED, color_button, color_picker,
};
use nesso_ui::{Theme, theme};
use rune::{El, Tx, row};

use crate::Gallery;

#[derive(Default)]
pub struct Colors {
    picker: ColorState,
    is_open: bool,
}

impl Colors {
    pub fn open(&mut self, color: &str) {
        self.picker = ColorState::new("Color", [24.0, 24.0, 72.0, 36.0], Some(color), theme(false));
        self.is_open = true;
    }
}

pub fn buttons(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    if g.colors.is_open {
        color_picker(
            theme,
            &g.colors.picker,
            |g: &mut Gallery| &mut g.colors.picker,
            |_, _: ColorChange, _| {},
            |g, _: &mut Tx| g.colors.is_open = false,
            overlays,
        );
    }
    let colors = [Some("sand"), Some("#3b82c4"), Some(MIXED), None];
    let buttons = colors.map(|color| color_button(theme, "Color", color, |_: &mut Gallery, _| {}));
    row().gap(12.0).children(buttons)
}
