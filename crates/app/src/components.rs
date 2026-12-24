//! What the views of plugins are made of. The host's `entry.js` puts these in `nesso` and says what
//! each can be given; here a wrong value is an error that says what is accepted.

use crate::window::Nesso;
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::theme;
use rune::{El, GridTrack, TextStyle, Tx, col, el, row, text};
use rune_psychoscript::{HostNode, NodeArgs, Prop};
use std::mem;

pub fn all() -> [HostNode; 4] {
    [
        HostNode::new("Column", |args| {
            let align = one_of(args, "align", &[START, CENTER, END, STRETCH])?;
            holding(args, align(col()))
        }),
        HostNode::new("Row", |args| {
            let align = one_of(args, "align", &[CENTER, START, END, STRETCH])?;
            let row = if flag(args, "wrap")? {
                row().flex_wrap()
            } else {
                // Unlike in a flex row, texts narrow down to their longest word and no further.
                let columns = vec![GridTrack::auto(); args.children.len()];
                el().grid_columns(&columns).justify_start()
            };
            holding(args, align(row))
        }),
        HostNode::new("Text", |args| {
            let ty = &theme(args.dark()).ty;
            let title = TextStyle::new(28.0, 450.0).lh(36.0);
            let sizes = [
                ("body", ty.ui),
                ("small", ty.small_medium),
                ("title", title),
            ];
            let size = one_of(args, "size", &sizes)?;
            let color = match args.get("color") {
                None => args.palette("text"),
                Some(Prop::String(name)) => args.palette(name),
                Some(_) => None,
            };
            let color = color
                .ok_or("its color is a name, such as muted, one of the presets, or \"#rrggbb\"")?;
            Ok(text(words(args)?)
                .font(size)
                .color(color)
                .wrap()
                .max_w_full())
        }),
        HostNode::new("Button", |args| {
            let variants = [
                ("secondary", ButtonVariant::Outline),
                ("primary", ButtonVariant::Submit),
                ("ghost", ButtonVariant::Ghost),
            ];
            let variant = one_of(args, "variant", &variants)?;
            let press = args.press_later("onPress");
            let press = press.ok_or("its onPress is the function to call")?;
            let button = Button::new(words(args)?).variant(variant);
            let button = button.disabled(flag(args, "disabled")?);
            let button = button.on_press(move |nesso: &mut Nesso, tx: &mut Tx| {
                press.run(nesso, tx, Vec::new());
            });
            Ok(button.build(theme(args.dark())))
        }),
    ]
}

type Align = (&'static str, fn(El) -> El);
const START: Align = ("start", El::items_start);
const CENTER: Align = ("center", El::items_center);
const END: Align = ("end", El::items_end);
const STRETCH: Align = ("stretch", El::items_stretch);

/// A column or a row, with what it holds.
fn holding(args: &mut NodeArgs, el: El) -> Result<El, String> {
    // Never wider than what it is in, so that its texts wrap.
    let el = el.max_w_full();
    let el = el.gap(points(args, "gap")?);
    let el = el.padding(points(args, "padding")?);
    Ok(el.children(mem::take(&mut args.children)))
}

fn words(args: &NodeArgs) -> Result<String, String> {
    if args.children.is_empty() {
        Ok(args.content().unwrap_or_default().to_owned())
    } else {
        Err("it can hold only text".into())
    }
}

/// The first, if there is none.
fn one_of<T: Copy>(args: &NodeArgs, name: &str, all: &[(&str, T)]) -> Result<T, String> {
    let found = match args.get(name) {
        None => all.first(),
        Some(Prop::String(given)) => all.iter().find(|(name, _)| name == given),
        Some(_) => None,
    };
    found.map(|(_, value)| *value).ok_or_else(|| {
        let names: Vec<_> = all.iter().map(|(name, _)| *name).collect();
        format!("its {name} is one of {}", names.join(", "))
    })
}

fn points(args: &NodeArgs, name: &str) -> Result<f32, String> {
    match args.get(name) {
        None => Ok(0.0),
        Some(Prop::Number(points)) if points.is_finite() && *points >= 0.0 => Ok(*points as f32),
        Some(_) => Err(format!("its {name} is a number of points")),
    }
}

fn flag(args: &NodeArgs, name: &str) -> Result<bool, String> {
    match args.get(name) {
        None => Ok(false),
        Some(Prop::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("its {name} is true or false")),
    }
}
