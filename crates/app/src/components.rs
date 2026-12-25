//! What the views of plugins are made of. The host's `entry.js` puts these in `nesso` and says what
//! each can be given; here a wrong value is an error that says what is accepted.

pub mod scene;

use crate::colors;
use crate::plugins::{ESCAPE, Handled, Handlers, SPACE, handles};
use crate::window::Nesso;
use nesso_ui::components::button::{Button, ButtonVariant, detailed};
use nesso_ui::components::color_picker::{ColorState, MIXED, color_button};
use nesso_ui::components::icon_button::toggle_button;
use nesso_ui::components::list_row::ListRow;
use nesso_ui::components::note_view::note_view;
use nesso_ui::components::progress::progress;
use nesso_ui::components::scene::Camera;
use nesso_ui::components::section::section;
use nesso_ui::{PRESETS, chosen_color, icons, t, theme};
use rune::{Color, El, GridTrack, Shadow, TextStyle, Tx, col, el, row, text};
use rune_psychoscript::{HostNode, NodeArgs, Press, Prop};
use std::{mem, rc::Rc};

/// All their scenes share one camera, because only one is shown at a time.
pub fn all(camera: Rc<Camera>, handlers: Handlers) -> [HostNode; 11] {
    [
        scene::node(camera, handlers.clone()),
        HostNode::new("Column", |args| {
            let align = one_of(args, "align", &[START, CENTER, END, STRETCH])?;
            let widest = match args.get("maxWidth") {
                None => None,
                _ => Some(points(args, "maxWidth")?),
            };
            let column = holding(args, align(col()))?;
            Ok(match widest {
                Some(widest) => {
                    let column = column.w_full().max_w(widest);
                    row().w_full().justify_center().child(column)
                }
                None => column,
            })
        }),
        HostNode::new("Footer", |args| {
            let c = &theme(args.dark()).c;
            let footer = holding(args, col().w_full())?.fill(c.bg_base);
            let line = Shadow {
                y: -1.0,
                color: c.border_base,
                ..Shadow::default()
            };
            // It would cover the lines at the sides of the center.
            let footer = col().w_full().px(1.0).child(footer);
            Ok(footer.sticky_bottom(0.0).stuck_shadow(line))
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
            let color = color(args)?.or_else(|| args.palette("text"));
            Ok(text(words(args)?)
                .font(size)
                .color(color.expect("it is one of ours"))
                .wrap()
                .max_w_full())
        }),
        HostNode::new("Button", move |args| {
            let press = function(args, "onPress")?;
            let on_press = calls(press.clone());
            let (theme, label) = (theme(args.dark()), words(args)?);
            let disabled = flag(args, "disabled")?;
            let shortcut = shortcut(args)?;
            let key = shortcut.map(|key| match key {
                SPACE => t!("key.space").to_owned(),
                ESCAPE => "Esc".to_owned(),
                key => key.to_string(),
            });
            let button = if args.get("icon").is_some() {
                let extra = args.get("variant").or(args.get("detail"));
                if label.is_empty() || extra.is_some() {
                    let problem = "with an icon it has a text, which says what it does, and no \
                                   variant or detail";
                    return Err(problem.into());
                }
                let icons = [
                    ("bold", &icons::BOLD),
                    ("italic", &icons::ITALIC),
                    ("strikethrough", &icons::STRIKETHROUGH),
                    ("group", &icons::GROUP),
                ];
                let icon = one_of(args, "icon", &icons)?;
                let (label, pressed) = match args.get("pressed") {
                    Some(Prop::Bool(pressed)) => (label, Some(*pressed)),
                    Some(Prop::String(mixed)) if mixed == MIXED => {
                        (t!("plugin.only-some", label = label), None)
                    }
                    _ => return Err("its pressed is true, false, or \"mixed\"".into()),
                };
                let button = toggle_button(icon, label, pressed).disabled(disabled);
                let button = match key {
                    Some(key) => button.shortcut(key),
                    None => button,
                };
                button.on_press(on_press).build(theme)
            } else {
                if args.get("pressed").is_some() {
                    return Err("only with an icon it has pressed".into());
                }
                let variants = [
                    ("secondary", ButtonVariant::Outline),
                    ("primary", ButtonVariant::Submit),
                    ("ghost", ButtonVariant::Ghost),
                ];
                let variant = one_of(args, "variant", &variants)?;
                let detail = written(args, "detail")?;
                let button = Button::new(&label).variant(variant).disabled(disabled);
                let button = button.on_press(on_press);
                detailed(theme, button, &label, key.as_deref(), detail.as_deref())
            };
            Ok(match shortcut.filter(|_| !disabled) {
                Some(key) => handles(&handlers, Handled::Key(key), &press, button),
                None => button,
            })
        }),
        HostNode::new("ColorPicker", |args| {
            let label = written(args, "label")?.ok_or("its label is the text that says of what")?;
            let on_change = function(args, "onChange")?;
            let color = match args.get("color") {
                None => None,
                Some(Prop::String(color))
                    if color == MIXED || chosen_color(color, args.dark()).is_some() =>
                {
                    Some(color.clone())
                }
                Some(_) => {
                    let presets = PRESETS.join(", ");
                    return Err(format!(
                        "its color is {presets}, \"#rrggbb\", \"mixed\", or nothing"
                    ));
                }
            };
            let theme = theme(args.dark());
            let (name, shown) = (label.clone(), color.clone());
            let open = move |nesso: &mut Nesso, button| {
                let state = ColorState::new(&name, button, shown.as_deref(), theme);
                colors::open(nesso, state, on_change.clone());
            };
            Ok(color_button(theme, &label, color.as_deref(), open))
        }),
        HostNode::new("Item", |args| {
            let theme = theme(args.dark());
            let press = function(args, "onPress")?;
            let (label, detail) = (words(args)?, written(args, "detail")?);
            let detail = detail.filter(|detail| !detail.is_empty());
            let name = label.clone();
            let said = [Some(label), detail.clone()].into_iter().flatten();
            let mut row = ListRow::new(said.collect::<Vec<_>>().join(", "))
                .title_with(|font, ink| text(name).font(font).color(ink).truncate())
                .selected(flag(args, "selected")?);
            if let Some(color) = color(args)? {
                let dot = el().size(11.0, 11.0).radius(3.0).fill(color);
                row = row.leading(dot.border(1.0, theme.c.border_base));
            }
            if let Some(detail) = detail {
                let detail = text(detail).font(theme.ty.small);
                row = row.trailing_accessory(detail.color(theme.c.text_muted));
            }
            Ok(row.on_press(calls(press)).build(theme))
        }),
        HostNode::new("Group", |args| {
            let title =
                written(args, "title")?.ok_or("its title is the text above what it holds")?;
            let detail = written(args, "detail")?.unwrap_or_default();
            let open = flag(args, "open")?;
            let toggle = calls(function(args, "onToggle")?);
            let content = mem::take(&mut args.children);
            let theme = theme(args.dark());
            Ok(section(
                theme, &title, &title, &detail, open, toggle, content,
            ))
        }),
        HostNode::new("Note", |args| {
            Ok(note_view::<Nesso>(theme(args.dark()), &words(args)?))
        }),
        HostNode::new("Progress", |args| {
            let label = written(args, "label")?.ok_or("its label is the text that says of what")?;
            match args.get("value") {
                Some(Prop::Number(value)) if (0.0..=1.0).contains(value) => {
                    Ok(progress(theme(args.dark()), &label, *value as f32))
                }
                _ => Err("its value is a number from 0 to 1".into()),
            }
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

/// A short text about it, or a number.
fn written(args: &NodeArgs, name: &str) -> Result<Option<String>, String> {
    match args.get(name) {
        None => Ok(None),
        Some(Prop::String(text)) => Ok(Some(text.clone())),
        Some(Prop::Number(number)) if number.is_finite() => Ok(Some(number.to_string())),
        Some(_) => Err(format!("its {name} is a text or a number")),
    }
}

fn function(args: &NodeArgs, name: &str) -> Result<Rc<Press>, String> {
    let press = args.press_later(name).map(Rc::new);
    press.ok_or_else(|| format!("its {name} is the function to call"))
}

fn calls(press: Rc<Press>) -> impl Fn(&mut Nesso, &mut Tx) {
    move |nesso, tx| press.run(nesso, tx, Vec::new())
}

fn color(args: &NodeArgs) -> Result<Option<Color>, String> {
    let color = match args.get("color") {
        None => return Ok(None),
        Some(Prop::String(name)) => args.palette(name),
        Some(_) => None,
    };
    let problem = "its color is a name, such as muted, one of the presets, or \"#rrggbb\"";
    color.map(Some).ok_or_else(|| problem.into())
}

fn shortcut(args: &NodeArgs) -> Result<Option<char>, String> {
    let key = match args.get("shortcut") {
        None => return Ok(None),
        Some(Prop::String(key)) => match key.as_str() {
            "Space" => Some(SPACE),
            "Escape" => Some(ESCAPE),
            key => key.parse().ok().filter(char::is_ascii_alphanumeric),
        },
        Some(_) => None,
    };
    // F shows everything on the map.
    let key = key.map(|key| key.to_ascii_uppercase());
    let problem = "its shortcut is Space, Escape, a digit in quotes, or a letter other than F";
    let key = key.filter(|&key| key != 'F').ok_or(problem)?;
    Ok(Some(key))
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
