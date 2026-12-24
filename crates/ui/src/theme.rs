//! The current app's colors and sizes, given to Rune Kit as its tokens. Only the tokens our
//! components read are set; the others follow from the background, the text, and the primary color.

use std::sync::LazyLock;

use rune::{Color, Shadow, TextStyle, color::hex, color::oklch, theme::for_blend};
use rune_kit::{
    ButtonMetrics, CheckboxColors, DialogMetrics, FieldMetrics, IconButtonMetrics, Kit,
    MenuMetrics, PaletteFocus, PaletteSeed, PopupRowMetrics, TooltipAppearance, TooltipStyle,
    legible,
};

use crate::icons;

pub const FONTS: &[&[u8]] = &[include_bytes!("../assets/Geist.ttf")];
/// The second is for code: the system's own.
pub const FAMILIES: (&str, &str) = ("Geist", "ui-monospace");

pub fn theme(dark: bool) -> &'static Kit {
    static LIGHT: LazyLock<Kit> = LazyLock::new(|| build(false));
    static DARK: LazyLock<Kit> = LazyLock::new(|| build(true));
    if dark { &DARK } else { &LIGHT }
}

/// How `help` texts look, for `Cx::help_look`.
pub fn tooltips(theme: &Kit) -> rune::HelpLook {
    TooltipStyle::from_kit(theme, TooltipAppearance::Standard)
        .padding(8.0, 4.0)
        .help_look()
}

/// The names of the colors that follow the theme.
pub const PRESETS: [&str; 8] = [
    "neutral", "sand", "peach", "rose", "sage", "mint", "sky", "lavender",
];

/// A color a person can give to something: one of [`PRESETS`], or
/// `#rrggbb`, the same in both themes.
pub fn chosen_color(name: &str, dark: bool) -> Option<Color> {
    let (light, dark_) = match name {
        "neutral" => (0xffffffff, 0x303134ff),
        "sand" => (0xf3ead5ff, 0x463e2eff),
        "peach" => (0xf5e3d5ff, 0x47372eff),
        "rose" => (0xf5dfe2ff, 0x473339ff),
        "sage" => (0xe1ecdeff, 0x343e35ff),
        "mint" => (0xdceee8ff, 0x2f413fff),
        "sky" => (0xdfeaf5ff, 0x303b4cff),
        "lavender" => (0xe9e2f3ff, 0x3a364aff),
        _ if name.len() == 7 => return hex(name),
        _ => return None,
    };
    Some(Color::srgba(if dark { dark_ } else { light }))
}

/// How many colors [`outline_color`] has.
pub const OUTLINES: usize = 8;

/// A color to tell some things from others, the same in both themes. Two in a row are close.
pub fn outline_color(number: usize) -> Color {
    oklch(0.68, 0.08, 25.0 + 360.0 / OUTLINES as f32 * number as f32)
}

/// The text of the light or of the dark theme, whichever is easier to read on this color. Between
/// the two, where neither is enough, it gets closer to black or white.
pub fn text_on(color: Color) -> Color {
    legible(theme_on(color).c.text_base, color, 4.5)
}

/// The light or the dark theme, whichever is easier to read on this color.
pub fn theme_on(color: Color) -> &'static Kit {
    // Under this luminance white has more contrast than black.
    theme(color.luminance() < 0.179)
}

fn build(dark: bool) -> Kit {
    let color = |light, dark_| Color::srgba(if dark { dark_ } else { light });
    let background = color(0xffffffff, 0x1c1d20ff);
    let text = color(0x2f3237ff, 0xe3e5e8ff);
    let sidebar = color(0xf4f5f6ff, 0x212226ff);
    let primary = color(0x1a202bff, 0xe6e8ecff);
    let primary_hover = color(0x0f141cff, 0xffffffff);
    let on_primary = color(0xffffffff, 0x1a202bff);
    let muted = color(0x62666dff, 0x9a9fa7ff);
    let hover = for_blend(color(0x1a202b0a, 0xffffff0f), background);
    let pressed = color(0xe6e8ebff, 0x2e3035ff);
    let border = color(0xdcdfe3ff, 0x33363bff);
    let line = color(0x8d929aff, 0x6d7179ff);
    let shadow = for_blend(color(0x00000014, 0x00000066), background);

    let seed = PaletteSeed {
        bg: background,
        fg: text,
        accent: primary,
    };
    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Custom(primary));

    let c = &mut kit.c;
    c.bg_deep = sidebar;
    (c.hover, c.surface_raised_hover, c.pressed) = (hover, hover, pressed);
    (c.text_muted, c.text_weak, c.icon_muted, c.std_icon) = (muted, muted, muted, muted);
    (c.border_muted, c.border_base, c.border_weak) = (border, border, border);
    // For what is drawn with lines, such as a map: a border would be too faint.
    c.border_active = line;
    (c.surface_raised, c.surface_float, c.layer_01) = (background, background, background);
    c.text_invert_strong = text;
    // The primary button, which Rune Kit calls `Submit`.
    (c.bg_icon_button_contrast, c.submit_fg) = (primary, on_primary);
    (c.submit_hover, c.contrast_pressed) = (primary_hover, primary_hover);
    c.submit_highlight = Color::TRANSPARENT;
    kit.elevation.button_contrast = Vec::new();
    // Text fields too.
    kit.elevation.button_neutral = vec![Shadow {
        spread: 1.0,
        color: border,
        ..Shadow::default()
    }];
    kit.elevation.md = vec![Shadow {
        y: 8.0,
        blur: 24.0,
        color: shadow,
        ..Shadow::default()
    }];

    let font = TextStyle::new(13.0, 400.0).lh(19.0);
    (kit.ty.ui, kit.ty.ui_medium) = (font, font);
    kit.ty.ui_compact = font;
    let small = TextStyle::new(11.0, 400.0).lh(14.0);
    (kit.ty.small_medium, kit.ty.text_xsmall_medium) = (small, small);
    // A menu item is as tall as its line plus 8 points.
    kit.ty.text_small_medium = font.lh(28.0);

    (kit.radius.sm, kit.radius.md) = (8.0, 10.0);
    kit.glyph.chevron_down = &icons::CHEVRON_DOWN;
    kit.glyph.clear = &icons::X;
    let mut buttons = ButtonMetrics::kit(&kit);
    buttons.regular = ButtonMetrics {
        height: 36.0,
        padding_x: 10.0,
        radius: 8.0,
        icon: 14.0,
    };
    kit.metrics.button = Some(buttons);
    let mut icon_buttons = IconButtonMetrics::kit(&kit);
    icon_buttons.regular = IconButtonMetrics {
        size: 28.0,
        radius: 8.0,
        icon: 14.0,
    };
    kit.metrics.icon_button = Some(icon_buttons);
    kit.metrics.menu = Some(MenuMetrics {
        border_color: Some(border),
        ..MenuMetrics::kit(&kit)
    });
    kit.metrics.field = Some(FieldMetrics {
        height: 36.0,
        padding_x: 10.0,
        radius: 8.0,
        ..FieldMetrics::kit(&kit)
    });
    kit.metrics.checkbox = Some(CheckboxColors {
        fill: primary,
        border: primary,
        mark: on_primary,
        radius: 4.0,
        ..CheckboxColors::kit(&kit)
    });
    kit.metrics.popup_row = Some(PopupRowMetrics {
        height: 36.0,
        ..PopupRowMetrics::kit(&kit)
    });
    kit.metrics.dialog = Some(DialogMetrics {
        radius: 16.0,
        padding: 20.0,
        ..DialogMetrics::kit(&kit)
    });
    kit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn a_text_is_readable_on_every_color() {
        for (name, dark) in PRESETS
            .iter()
            .flat_map(|name| [(name, false), (name, true)])
        {
            let text = text_on(chosen_color(name, dark).expect(name));
            assert_eq!(text, theme(dark).c.text_base, "{name}");
        }
        // Every 17th value of each channel, from black to white.
        for rgb in 0..16_u32.pow(3) {
            let color = [8, 4, 0].map(|by| format!("{0:x}{0:x}", rgb >> by & 15));
            let color =
                chosen_color(&format!("#{}", color.concat()), false).expect("it is a whole code");
            let found = contrast(text_on(color), color);
            assert!(found >= 4.5, "{}: {found}", color.hex());
        }
    }

    #[test]
    fn only_a_preset_or_a_whole_code_is_a_chosen_color() {
        for wrong in [
            "",
            "gold",
            "Sand",
            "ffd400",
            "#fd0",
            "#ffd40g",
            "#ffd€",
            "#ffd400ff",
        ] {
            assert_eq!(chosen_color(wrong, false), None, "{wrong}");
        }
        assert!(chosen_color("#FFd400", false).is_some());
    }
}
