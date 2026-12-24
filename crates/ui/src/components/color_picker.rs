use rune::{Cursor, El, Live, TextEdit, Tx, el, icon, row};
use rune_kit::headless::{RadioGroup, RadioItem, RovingAxis};
use rune_kit::{ColorPicker, ColorPickerLabel, Hsv, Placement, Popover, TextInput};

use super::button::{Button, ButtonVariant};
use crate::theme::PRESETS;
use crate::{Theme, chosen_color, icons, t};

/// The color of things that have different ones.
pub const MIXED: &str = "mixed";

/// An open picker. A color is as in [`chosen_color`], or [`MIXED`], or none.
#[derive(Default)]
pub struct ColorState {
    label: String,
    /// Where the button that opened it was, in the window.
    button: [f32; 4],
    color: Option<String>,
    /// Where that color is in the square. It keeps the hue of a gray, which its code loses.
    at: Hsv,
    /// The color being tried, until it is chosen or given up.
    tried: Option<Hsv>,
    code: TextEdit,
}

/// What the person does in the picker.
#[derive(Debug, PartialEq)]
pub enum ColorChange {
    /// Tries this color, before choosing it.
    Move(String),
    /// Chooses a color, or none.
    End(Option<String>),
    /// Gives up the one being tried.
    Cancel,
}

impl ColorState {
    pub fn new(label: &str, button: [f32; 4], color: Option<&str>, theme: &Theme) -> Self {
        let mut state = Self {
            label: label.to_owned(),
            button,
            ..Self::default()
        };
        state.show(color, theme);
        state
    }

    fn show(&mut self, color: Option<&str>, theme: &Theme) {
        let shown = color.and_then(|color| chosen_color(color, theme.dark));
        self.at = Hsv::from_color(shown.unwrap_or(theme.c.bg_base));
        self.color = color.map(str::to_owned);
        self.tried = None;
        self.show_code(shown.is_some());
    }

    fn show_code(&mut self, there_is: bool) {
        let code = if there_is {
            self.at.hex()
        } else {
            String::new()
        };
        self.code.replace_text(code);
    }

    fn choose(&mut self, color: Option<&str>, theme: &Theme) -> ColorChange {
        self.show(color, theme);
        ColorChange::End(self.color.clone())
    }

    fn drag(&mut self, to: Hsv) -> ColorChange {
        self.code.replace_text(to.hex());
        self.tried = Some(to);
        ColorChange::Move(to.hex())
    }

    /// Only a whole code is a color: `#ffd` isn't one yet when typing `#ffd400`.
    fn write(&mut self) -> Option<ColorChange> {
        let code = self.code.text.trim().trim_start_matches('#');
        let written = Hsv::from_hex(code).filter(|_| code.len() == 6);
        let Some(written) = written else {
            return self.tried.take().map(|_| ColorChange::Cancel);
        };
        self.tried = Some(written);
        Some(ColorChange::Move(written.hex()))
    }

    /// Chooses the color being tried, if there is one. To call also when the picker closes.
    pub fn finish(&mut self) -> Option<ColorChange> {
        let change = self.tried.take().map(|tried| {
            self.at = tried;
            self.color = Some(tried.hex());
            ColorChange::End(self.color.clone())
        });
        self.restore_code();
        change
    }

    pub fn cancel(&mut self) -> Option<ColorChange> {
        let change = self.tried.take().map(|_| ColorChange::Cancel);
        self.restore_code();
        change
    }

    fn restore_code(&mut self) {
        self.show_code(self.color.as_deref().is_some_and(|color| color != MIXED));
    }
}

/// A swatch with the name of its color. `open` gets where it is, for the picker.
pub fn color_button<S: 'static>(
    theme: &Theme,
    label: &str,
    color: Option<&str>,
    open: impl Fn(&mut S, [f32; 4]) + 'static,
) -> El {
    let drawn = Live::new([0.0; 4]);
    let button = drawn.clone();
    let name = color_name(color);
    Button::new(&name)
        .variant(ButtonVariant::Outline)
        .leading(swatch(theme, color, 16.0))
        .help(t!("color.of", label = label, color = name))
        .on_press(move |state: &mut S| open(state, button.get()))
        .build(theme)
        .drawn_rect_into(&drawn)
}

/// The open picker, under its button or where the window has space. While it is open it
/// keeps the keyboard. `on_close` runs for Esc and for a click outside.
pub fn color_picker<S: 'static>(
    theme: &'static Theme,
    state: &ColorState,
    access: fn(&mut S) -> &mut ColorState,
    on_change: fn(&mut S, ColorChange, &mut Tx),
    on_close: fn(&mut S, &mut Tx),
    overlays: &mut Vec<El>,
) {
    let send = move |s: &mut S, change: Option<ColorChange>, tx: &mut Tx| {
        if let Some(change) = change {
            on_change(s, change, tx);
        }
    };
    let shown = state.tried.unwrap_or(state.at);
    let is_given = |color: Option<&str>| state.tried.is_none() && state.color.as_deref() == color;
    let presets = [None].into_iter().chain(PRESETS.map(Some)).map(|color| {
        let mut swatch = theme.focus_ring(swatch(theme, color, 20.0), 2.0, 2.0);
        if is_given(color) {
            swatch = swatch.outline(1.5, 2.0, theme.c.text_base);
        }
        let swatch = swatch.cursor(Cursor::Pointer).help(color_name(color));
        RadioItem::new(color.unwrap_or_default(), color_name(color))
            .checked(is_given(color))
            .visual(swatch)
    });
    let presets = RadioGroup::new("presets")
        .label(t!("color.presets"))
        .axis(RovingAxis::Horizontal)
        // Each choice is an undo step.
        .no_focus_follows()
        .container(row().w_full().justify_between())
        .items(presets)
        .on_select_tx(move |s: &mut S, _, id, tx| {
            let change = access(s).choose(Some(id).filter(|id| !id.is_empty()), theme);
            on_change(s, change, tx);
        });

    let code = TextInput::new(&state.code)
        .label(t!("color.code"))
        .placeholder("#rrggbb")
        .width(None)
        .height(28.0)
        .on_edit(move |s: &mut S| &mut access(s).code)
        .on_change(move |s: &mut S, tx| {
            let change = access(s).write();
            send(s, change, tx);
        })
        .on_submit(move |s: &mut S, tx| {
            let change = access(s).finish();
            send(s, change, tx);
        })
        .on_blur(move |s: &mut S, tx| {
            let change = access(s).finish();
            send(s, change, tx);
        });
    let preview = el()
        .size(28.0, 28.0)
        .radius(6.0)
        .fill(shown.to_color())
        .border(1.0, theme.c.border_base)
        .a11y_hidden();
    let code = code.build(theme).grow(1.0).min_w(0.0);
    // Its own field takes `#ffd` for a color, and an empty one for the color in the square.
    let picker = ColorPicker::new(shown)
        .labels(|label| {
            Some(match label {
                ColorPickerLabel::Square => t!("color.square").into(),
                ColorPickerLabel::SquareValue {
                    saturation,
                    brightness,
                } => t!(
                    "color.square-value",
                    saturation = saturation,
                    brightness = brightness
                ),
                ColorPickerLabel::Hue => t!("color.hue").into(),
                _ => return None,
            })
        })
        .on_change(move |s: &mut S, to, tx| {
            let change = access(s).drag(to);
            on_change(s, change, tx);
        })
        .on_commit(move |s: &mut S, _, tx| {
            let change = access(s).finish();
            send(s, change, tx);
        })
        .on_cancel(move |s: &mut S, _, tx| {
            let change = access(s).cancel();
            send(s, change, tx);
        })
        .footer(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(preview)
                .child(code),
        );

    let mut surface = Vec::new();
    Popover::new("color-picker")
        .open(true)
        .label(&state.label)
        .anchor_rect(state.button)
        .placement(Placement::BottomStart)
        .width(264.0)
        // What had the keyboard gets it back.
        .focus_return(false)
        .child(presets.build())
        .child(picker.build(theme).pt(12.0))
        .build_overlay(theme, &mut surface);
    // Its own way to close lets Tab out.
    overlays.extend(surface.into_iter().map(|it| it.modal_tx(true, on_close)));
}

fn color_name(color: Option<&str>) -> String {
    let name = match color {
        None => t!("color.none"),
        Some(MIXED) => t!("color.mixed"),
        Some("neutral") => t!("color.neutral"),
        Some("sand") => t!("color.sand"),
        Some("peach") => t!("color.peach"),
        Some("rose") => t!("color.rose"),
        Some("sage") => t!("color.sage"),
        Some("mint") => t!("color.mint"),
        Some("sky") => t!("color.sky"),
        Some("lavender") => t!("color.lavender"),
        Some(code) => code,
    };
    name.into()
}

fn swatch(theme: &Theme, color: Option<&str>, size: f32) -> El {
    let c = &theme.c;
    let swatch = el().size(size, size).radius(size / 4.0);
    match color {
        None => swatch.child(icon(&icons::BAN, size).color(c.icon_muted)),
        Some(MIXED) => swatch
            .linear_gradient(
                std::f32::consts::FRAC_PI_4,
                [(0.5, c.border_active), (0.5, c.bg_base)],
            )
            .border(1.0, c.border_active),
        Some(color) => {
            let fill = chosen_color(color, theme.dark).unwrap_or(c.bg_base);
            swatch.fill(fill).border(1.0, c.border_base)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    fn state(color: Option<&str>) -> ColorState {
        ColorState::new("Color", [0.0; 4], color, theme(false))
    }

    fn write(state: &mut ColorState, code: &str) -> Option<ColorChange> {
        state.code.replace_text(code);
        state.write()
    }

    fn end(color: &str) -> Option<ColorChange> {
        Some(ColorChange::End(Some(color.into())))
    }

    #[test]
    fn only_a_whole_code_is_tried_and_chosen() {
        let mut state = state(Some("sand"));
        assert_eq!(state.code.text, "#f3ead5");
        for not_yet in ["", "#ff", "#ffd", "#ffd4", "#ffd40g", "#ffd4000"] {
            assert_eq!(write(&mut state, not_yet), None, "{not_yet}");
        }
        assert_eq!(state.finish(), None);
        assert_eq!(state.code.text, "#f3ead5");

        let tried = Some(ColorChange::Move("#ffd400".into()));
        assert_eq!(write(&mut state, " FFD400 "), tried);
        assert_eq!(write(&mut state, "#ffd40"), Some(ColorChange::Cancel));
        assert_eq!(state.finish(), None);
        write(&mut state, "#FFD400");
        assert_eq!(state.finish(), end("#ffd400"));
        assert_eq!(state.finish(), None);
        assert_eq!(state.code.text, "#ffd400");
    }

    #[test]
    fn a_color_given_up_leaves_the_one_before() {
        for (color, code) in [(None, ""), (Some(MIXED), ""), (Some("#ffd400"), "#ffd400")] {
            let mut state = state(color);
            let before = state.at;
            state.drag(Hsv::new(200.0, 0.5, 0.5));
            assert_eq!(state.cancel(), Some(ColorChange::Cancel));
            assert_eq!(state.cancel(), None);
            assert_eq!((state.color.as_deref(), state.at), (color, before));
            assert_eq!(state.code.text, code);
        }
    }
}
