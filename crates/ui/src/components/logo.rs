use rune::{El, Icon, col, icon};

use crate::Theme;

static LOGO: Icon = Icon::svg("LOGO", include_str!("../../assets/logo.svg"));

/// The name of Nesso as it is drawn, in the color of the text.
pub fn logo(theme: &Theme) -> El {
    // An icon is a square, and this one is much wider than tall.
    let (width, height) = (85.0, 20.0);
    let drawn = icon(&LOGO, width).color(theme.c.text_base);
    let drawn = drawn.my((height - width) / 2.0).a11y_hidden();
    col()
        .size(width, height)
        .role("img")
        .label("Nesso")
        .child(drawn)
}
