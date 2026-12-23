//! The current app's colors and sizes, given to Rune Kit as its tokens. Only the tokens our
//! components read are set; the others follow from the background, the text, and the primary color.

use std::sync::LazyLock;

use rune::{Color, Shadow, TextStyle, theme::for_blend};
use rune_kit::{
    ButtonMetrics, CheckboxColors, DialogMetrics, FieldMetrics, IconButtonMetrics, Kit,
    MenuMetrics, PaletteFocus, PaletteSeed, PopupRowMetrics, TooltipAppearance, TooltipStyle,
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
