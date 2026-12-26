//! The colors of the theme in use and the current app's sizes, given to Rune Kit as its tokens. Only
//! the tokens our components read are set; the others follow from the background, the text, and the
//! primary color.

use std::{cell::Cell, sync::LazyLock};

use rune::theme::{for_blend, srgb_encode};
use rune::{Color, Shadow, TextStyle, color::hex, color::oklch};
use rune_kit::{
    ButtonMetrics, CheckboxColors, DialogMetrics, FieldMetrics, IconButtonMetrics, Kit,
    MenuMetrics, PaletteFocus, PaletteSeed, PopupRowMetrics, SegmentedMetrics, SwitchMetrics,
    TooltipAppearance, TooltipStyle, legible, over,
};

use crate::icons;

pub const FONTS: &[&[u8]] = &[include_bytes!("../assets/Geist.ttf")];
/// The second is for code: the system's own.
pub const FAMILIES: (&str, &str) = ("Geist", "ui-monospace");

thread_local! {
    /// Light and dark. The interface is all on one thread.
    static IN_USE: Cell<&'static [Kit; 2]> = {
        static KERNEL: LazyLock<[Kit; 2]> = LazyLock::new(|| both(kernel));
        Cell::new(&KERNEL)
    };
}

/// Of the theme in use, which is Kernel until [`use_theme`].
pub fn theme(dark: bool) -> &'static Kit {
    &IN_USE.get()[usize::from(dark)]
}

/// `color` gives those with the names in [`kernel`], light or dark. They stay in memory until the
/// program ends, so that reading them costs nothing.
pub fn use_theme(color: impl Fn(&str, bool) -> Color) {
    IN_USE.set(Box::leak(Box::new(both(color))));
}

/// The same as in its plugin, for when no other can be used.
fn kernel(name: &str, dark: bool) -> Color {
    let (light, dark_) = match name {
        "background" => (0xffffffff, 0x1c1d20ff),
        "surface" => (0xf4f5f6ff, 0x212226ff),
        "text" => (0x2f3237ff, 0xe3e5e8ff),
        "muted" => (0x62666dff, 0x9a9fa7ff),
        "border" => (0xdcdfe3ff, 0x33363bff),
        "line" => (0x8d929aff, 0x6d7179ff),
        "primary" => (0x1a202bff, 0xe6e8ecff),
        _ => unreachable!("{name} isn't a color of a theme"),
    };
    Color::srgba(if dark { dark_ } else { light })
}

fn both(color: impl Fn(&str, bool) -> Color) -> [Kit; 2] {
    [false, true].map(|dark| build(&color, dark))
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

/// A color a person can give to something: one of [`PRESETS`], or `#rrggbb`, the same in every theme.
pub fn chosen_color(name: &str, dark: bool) -> Option<Color> {
    // The light ones are the same in every theme; the dark ones are the background plus this much.
    let (light, added) = match name {
        "neutral" => (0xffffffff, [20, 20, 20]),
        "sand" => (0xf3ead5ff, [42, 33, 14]),
        "peach" => (0xf5e3d5ff, [43, 26, 14]),
        "rose" => (0xf5dfe2ff, [43, 22, 25]),
        "sage" => (0xe1ecdeff, [24, 33, 21]),
        "mint" => (0xdceee8ff, [19, 36, 31]),
        "sky" => (0xdfeaf5ff, [20, 30, 44]),
        "lavender" => (0xe9e2f3ff, [30, 25, 42]),
        _ if name.len() == 7 => return hex(name),
        _ => return None,
    };
    if !dark {
        return Some(Color::srgba(light));
    }
    let Color { r, g, b, .. } = theme(dark).c.bg_base;
    let [r, g, b] = [(r, added[0]), (g, added[1]), (b, added[2])].map(|(channel, added)| {
        ((srgb_encode(channel) * 255.0).round() as u8).saturating_add(added)
    });
    Some(Color::srgb_u8(r, g, b))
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

/// The strip, lines and words of a note written on different computers. The word tint is
/// relative to the field's background, so it doesn't add another 38% on top of the line.
pub(crate) fn note_review_colors(theme: &Kit) -> [Color; 3] {
    let bg = theme.c.bg_base;
    [0xeab3082e, 0x22c55e2e, 0x22c55e61].map(|tint| over(for_blend(Color::srgba(tint), bg), bg))
}

/// The light or the dark theme, whichever is easier to read on this color.
pub fn theme_on(color: Color) -> &'static Kit {
    // Under this luminance white has more contrast than black.
    theme(color.luminance() < 0.179)
}

/// To the nearest color that can be written, so that Kernel's come out exact.
fn rounded(color: Color) -> Color {
    hex(&color.hex()).expect("it reads what it writes")
}

fn build(color: &impl Fn(&str, bool) -> Color, dark: bool) -> Kit {
    let [background, surface, text, muted, border, line, primary] = [
        "background",
        "surface",
        "text",
        "muted",
        "border",
        "line",
        "primary",
    ]
    .map(|name| color(name, dark));
    // The rest follows, by the amounts that give Kernel the colors it had when each was chosen.
    let (hover, pressed, on_primary, shadow) = if dark {
        let light = color("primary", false);
        (Color::srgba(0xffffff0f), 0.77, light, 0x00000066)
    } else {
        let hover = primary.alpha(10.0 / 255.0);
        (hover, 0.715, background, 0x00000014)
    };
    let hover = for_blend(hover, background);
    let pressed = rounded(over(border.alpha(pressed), background));
    // More than a text needs, because the shortcut of a button is a fainter version of it.
    let on_primary = legible(on_primary, primary, 7.0);
    // Away from its text, which so gets easier to read.
    let is_text_darker = on_primary.luminance() < primary.luminance();
    let brighter = if is_text_darker { 1.262 } else { 0.475 };
    let primary_hover = rounded(Color {
        r: (primary.r * brighter).min(1.0),
        g: (primary.g * brighter).min(1.0),
        b: (primary.b * brighter).min(1.0),
        a: 1.0,
    });
    let shadow = for_blend(Color::srgba(shadow), background);

    let seed = PaletteSeed {
        bg: background,
        fg: text,
        accent: primary,
    };
    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Custom(primary));

    let c = &mut kit.c;
    c.bg_deep = surface;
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
    // A switch, off and on.
    (c.layer_04, c.knob, c.knob_on) = (line, background, background);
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
    let mut switches = SwitchMetrics::NS_SWITCH;
    switches.mini = SwitchMetrics {
        track_width: 32.0,
        track_height: 18.0,
        knob_width: 14.0,
        knob_height: 14.0,
        inset: 2.0,
    };
    kit.metrics.switch = Some(switches);
    // The backgrounds of two tabs don't touch.
    kit.metrics.segmented = Some(SegmentedMetrics {
        gap: 2.0,
        ..SegmentedMetrics::kit(&kit)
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
        // Those of the other themes are tested where they are.
        for background in ["#1c1d20", "#000000", "#2b2b3a"] {
            use_theme(|name, dark| match name {
                "background" if dark => hex(background).expect("it is a whole code"),
                _ => kernel(name, dark),
            });
            for (name, dark) in PRESETS
                .iter()
                .flat_map(|name| [(name, false), (name, true)])
            {
                let text = text_on(chosen_color(name, dark).expect(name));
                assert_eq!(text, theme(dark).c.text_base, "{background}: {name}");
            }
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
    fn what_follows_from_kernel_is_as_it_was_chosen_by_hand() {
        for (dark, pressed, submit_hover, submit_fg) in [
            (false, "#e6e8ebff", "#0f141cff", "#ffffffff"),
            (true, "#2e3035ff", "#ffffffff", "#1a202bff"),
        ] {
            let c = &theme(dark).c;
            let found = [c.pressed, c.submit_hover, c.submit_fg].map(|color| color.hex());
            assert_eq!(found, [pressed, submit_hover, submit_fg]);
        }
        let presets = PRESETS.map(|name| chosen_color(name, true).expect(name).hex());
        assert_eq!(
            presets,
            [
                "#303134ff",
                "#463e2eff",
                "#47372eff",
                "#473339ff",
                "#343e35ff",
                "#2f413fff",
                "#303b4cff",
                "#3a364aff"
            ]
        );
    }

    #[test]
    fn the_primary_button_is_easier_to_read_under_the_pointer() {
        for primary in ["#3b82f6", "#777777", "#1a202b", "#e6e8ec"] {
            use_theme(|name, dark| match name {
                "primary" => hex(primary).expect("it is a whole code"),
                _ => kernel(name, dark),
            });
            for c in [false, true].map(|dark| &theme(dark).c) {
                let still = contrast(c.submit_fg, c.bg_icon_button_contrast);
                let hovered = contrast(c.submit_fg, c.submit_hover);
                assert!(
                    still >= 4.5 && hovered > still,
                    "{primary}: {still}, {hovered}"
                );
            }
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
