//! What connects plugins to Nesso: those that come with the program, what their views and sections
//! are made of and where they go, and what their events do.

use crate::{
    center, clipboard, colors, components, details, window::Nesso, window::Phase, window::now,
    window::show_all,
};
use nesso_host::{Caller, Plugins, Sources, storage::Storage};
use nesso_ui::components::button::Button;
use nesso_ui::components::color_picker::{ColorState, MIXED, color_button};
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::icon_button::toggle_button;
use nesso_ui::components::scene::{
    Action, Camera, DragPhase, Layer, SceneEvent, Targets, scene, with_controls,
};
use nesso_ui::components::section::section;
use nesso_ui::{PRESETS, Theme, chosen_color, icons, language, t, text_on, theme};
use rune::{Color, El, TextStyle, Tx};
use rune_psychoscript::{Data, HostNode, NodeArgs, Press, ScriptOptions};
use serde_json::json;
use std::{
    any::Any,
    cell::RefCell,
    collections::BTreeMap,
    mem,
    rc::{Rc, Weak},
};

/// What the views and the sections on screen do when something else than their elements asks for it.
/// Weak, because one can be drawn again without it, or never shown.
pub type Handlers = Rc<RefCell<BTreeMap<Handled, Weak<Press>>>>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Handled {
    /// The key that also presses a button: a capital letter, a digit, [`SPACE`], or [`ESCAPE`].
    Key(char),
    /// In the scene.
    Paste,
}

pub const SPACE: char = ' ';
pub const ESCAPE: char = '\u{1b}';

pub fn handler(nesso: &Nesso, of: Handled) -> Option<Rc<Press>> {
    nesso.handlers.borrow().get(&of)?.upgrade()
}

/// Has this do it as long as the element is on screen.
pub fn handles(handlers: &Handlers, of: Handled, press: &Rc<Press>, el: El) -> El {
    // When it is drawn again, and when it comes back as it was, without a call to this function.
    let last = Rc::downgrade(press);
    handlers.borrow_mut().insert(of, last.clone());
    let (added, press, removed) = (handlers.clone(), press.clone(), handlers.clone());
    el.on_mount_any(move |tx| {
        added.borrow_mut().insert(of, Rc::downgrade(&press));
        tx.live_only();
    })
    .on_unmount_any(move |tx| {
        let mut handlers = removed.borrow_mut();
        // Something else can have taken its place.
        if handlers.get(&of).is_some_and(|it| it.ptr_eq(&last)) {
            handlers.remove(&of);
        }
        tx.live_only();
    })
}

/// None enabled yet. All their scenes share one camera, because only one is shown at a time.
pub fn none(camera: Rc<Camera>, handlers: Handlers) -> Plugins {
    let options = components::all(&handlers)
        .into_iter()
        .fold(ScriptOptions::new(), ScriptOptions::node)
        .palette(Rc::new(color))
        .node(scene_node(camera, handlers.clone()))
        .node(button_node(handlers))
        .node(color_node());
    Plugins::new(options, on_event, language::current(), now)
}

/// The plugins that come with the program. Nothing else tells them from the others.
pub fn bundled() -> [Sources; 2] {
    [maps(), review()]
}

pub fn maps() -> Sources {
    Sources::new()
        .with(
            "package.json",
            include_str!("../../../plugins/maps/package.json"),
        )
        .with("init.js", include_str!("../../../plugins/maps/init.js"))
        .with("boxes.js", include_str!("../../../plugins/maps/boxes.js"))
        .with("curves.js", include_str!("../../../plugins/maps/curves.js"))
}

pub fn review() -> Sources {
    Sources::new()
        .with(
            "package.json",
            include_str!("../../../plugins/review/package.json"),
        )
        .with("init.tsx", include_str!("../../../plugins/review/init.tsx"))
        .with("fsrs.ts", include_str!("../../../plugins/review/fsrs.ts"))
}

/// The names plugins use, so that they follow the theme without knowing it.
fn color(name: &str, dark: bool) -> Option<Color> {
    let c = &theme(dark).c;
    Some(match name {
        "background" => c.bg_base,
        "surface" => c.bg_deep,
        "text" => c.text_base,
        "muted" => c.text_muted,
        "border" => c.border_base,
        "line" => c.border_active,
        "primary" => c.bg_icon_button_contrast,
        _ => return chosen_color(name, dark),
    })
}

/// A view or a section, or why it isn't there.
pub fn draw(
    nesso: &Nesso,
    theme: &'static Theme,
    id: &str,
    label: &str,
    selected: &[String],
) -> Option<El> {
    let Phase::Open(storage) = &nesso.phase else {
        return None;
    };
    let (plugins, project) = (&nesso.plugins, nesso.explorer.open.as_deref());
    let was_stopped = plugins.is_stopped(id);
    let cut = clipboard::cut_here(nesso);
    let drawn = plugins.draw::<Nesso>(id, project, selected, &cut, theme.dark, storage);
    if drawn.is_err() && !was_stopped {
        // The script has started again, so what it drew before in this frame doesn't answer.
        nesso.handle.update(|_, _| {});
    }
    Some(drawn.unwrap_or_else(|problem| {
        let id = id.to_owned();
        let retry = Button::new(t!("plugin.try-again"))
            .on_press(move |nesso: &mut Nesso, _: &mut Tx| nesso.plugins.retry(&id));
        let title = t!("plugin.stopped", name = label);
        empty_state(theme, &title, &problem, Some(retry.build(theme)))
    }))
}

/// Those about what is selected, for the panel.
pub fn sections(nesso: &Nesso, theme: &'static Theme) -> impl Iterator<Item = El> {
    let shown = center::shown(nesso).map(|view| &view.id);
    nesso.plugins.sections().filter_map(move |it| {
        let selected = nesso.details.of_type(&it.record_type);
        let selected: Vec<_> = selected.map(|record| record.id.to_string()).collect();
        let about = !selected.is_empty() && (it.several || selected.len() == 1);
        if !about || it.view.is_some() && it.view.as_ref() != shown {
            return None;
        }
        // One that is closed runs no code.
        let open = !nesso.details.closed.contains(&it.id);
        let content = open.then(|| draw(nesso, theme, &it.id, &it.label, &selected));
        let id = it.id.clone();
        let toggle = move |nesso: &mut Nesso, _: &mut Tx| {
            let closed = &mut nesso.details.closed;
            if !closed.remove(&id) {
                closed.insert(id.clone());
            }
        };
        let content = content.flatten();
        Some(section(theme, &it.id, &it.label, "", open, toggle, content))
    })
}

/// `ui.button`.
fn button_node(handlers: Handlers) -> HostNode {
    HostNode::new("button", move |args| {
        let icon = match args.string("icon") {
            Some("bold") => &icons::BOLD,
            Some("italic") => &icons::ITALIC,
            Some("strikethrough") => &icons::STRIKETHROUGH,
            Some("group") => &icons::GROUP,
            _ => return Err("ui.button: its icon is bold, italic, strikethrough, or group".into()),
        };
        let label = args.string("label");
        let label = label.ok_or("ui.button: its label is the text that says what it does")?;
        let (label, pressed) = match args.data("pressed") {
            Some(Data::Bool(pressed)) => (label.to_owned(), Some(pressed)),
            Some(Data::String(mixed)) if mixed == "mixed" => {
                (t!("plugin.only-some", label = label), None)
            }
            _ => return Err("ui.button: its pressed is true, false, or \"mixed\"".into()),
        };
        let letter = match args.data("shortcut") {
            None | Some(Data::Nil) => None,
            Some(letter) => {
                let letter = letter.as_str().and_then(|letter| letter.parse().ok());
                let letter = letter.filter(char::is_ascii_alphabetic);
                let problem = "ui.button: its shortcut is a letter, such as \"G\"";
                Some(letter.ok_or(problem)?.to_ascii_uppercase())
            }
        };
        let press = args.press_later("onPress").map(Rc::new);
        let mut button = toggle_button(icon, label, pressed);
        if let Some(letter) = letter {
            button = button.shortcut(letter);
        }
        let pressing = press.clone();
        let button = button.on_press(move |nesso: &mut Nesso, tx: &mut Tx| {
            if let Some(press) = &pressing {
                press.run(nesso, tx, Vec::new());
            }
        });
        let button = button.build(theme(args.dark()));
        Ok(match (letter, press) {
            (Some(letter), Some(press)) => handles(&handlers, Handled::Key(letter), &press, button),
            _ => button,
        })
    })
}

/// `ui.color`.
fn color_node() -> HostNode {
    HostNode::new("color", |args| {
        let label = args.string("label");
        let label = label.ok_or("ui.color: its label is the text that says what it colors")?;
        let color = match args.data("color") {
            None | Some(Data::Nil) => None,
            Some(Data::String(color))
                if color == MIXED || chosen_color(&color, args.dark()).is_some() =>
            {
                Some(color)
            }
            _ => {
                return Err(format!(
                    "ui.color: its color is {}, \"#rrggbb\", \"mixed\", or nothing",
                    PRESETS.join(", ")
                ));
            }
        };
        let (theme, on_change) = (theme(args.dark()), args.press_later("onChange"));
        let (name, shown) = (label.to_owned(), color.clone());
        let open = move |nesso: &mut Nesso, button| {
            let state = ColorState::new(&name, button, shown.as_deref(), theme);
            colors::open(nesso, state, on_change.clone());
        };
        Ok(color_button(theme, label, color.as_deref(), open))
    })
}

/// `ui.scene`.
fn scene_node(camera: Rc<Camera>, handlers: Handlers) -> HostNode {
    HostNode::new("scene", move |args| {
        // The host's `entry.js` adds it as the last value.
        if !matches!(args.data("whole"), Some(Data::List(_))) {
            let problem =
                "ui.scene: it is too large; draw less, or put what has one style in one layer";
            return Err(problem.into());
        }
        let layers = match args.data("layers") {
            Some(Data::List(layers)) => layers,
            _ => Vec::new(),
        };
        let layers = layers.iter().map(|data| layer(args, data));
        let layers = layers.collect::<Option<_>>().ok_or(
            "ui.scene: a layer is { type: \"rects\", points: [x, y, width, height, …], color, \
             radius, border: { width, color, dashed }, ids, drag }, { type: \"curves\", points: \
             [x1, y1, cx1, cy1, cx2, cy2, x2, y2, …], width, color, ids, drag }, { type: \
             \"triangles\", points: [x1, y1, x2, y2, x3, y3, …], color }, or { type: \"texts\", \
             points: [x, y, …], texts, width, color, size, bold, italic, strikethrough }; its \
             points are finite numbers, and its color is background, surface, text, muted, border, \
             line, primary, neutral, sand, peach, rose, sage, mint, sky, lavender, or \"#rrggbb\", \
             which only rects can leave out; that of texts can also be { on: color }, to be \
             readable on it; each of its ids is a text, or a list of texts for a shape that stands \
             for several records; its opacity, optional, is a number from 0 to 1",
        )?;
        let reveal = args.data("reveal");
        let reveal = reveal.and_then(|reveal| numbers(&reveal)?.try_into().ok());
        let (click, drag) = (args.press_later("onClick"), args.press_later("onDrag"));
        let on_event = move |nesso: &mut Nesso, event: SceneEvent, tx: &mut Tx| {
            let number = |n: f32| Data::Number(n.into());
            let id = event.id.as_deref().map_or(Data::Nil, given_id);
            let [x, y] = event.at.map(number);
            let mut fields = vec![("id", id.clone()), ("x", x), ("y", y)];
            let handler = match event.action {
                // Every scene selects several in the same way.
                Action::Toggle => return details::toggle(nesso, texts(&id)),
                Action::Enclose(ids) => {
                    let ids = ids.iter().flat_map(|id| texts(&given_id(id)));
                    return details::select_with_relations(nesso, ids.collect());
                }
                Action::Click { double } => {
                    fields.push(("double", Data::Bool(double)));
                    &click
                }
                Action::Drag { by, phase } => {
                    let phase = match phase {
                        DragPhase::Move => "move",
                        DragPhase::End => "end",
                        DragPhase::Cancel => "cancel",
                    };
                    let [dx, dy] = by.map(number);
                    fields.extend([("phase", phase.into()), ("dx", dx), ("dy", dy)]);
                    &drag
                }
            };
            if let Some(handler) = handler {
                handler.run(nesso, tx, fields);
            }
        };
        let fit = args.string("fit").unwrap_or_default();
        let theme = theme(args.dark());
        let scene = scene(theme, &camera, layers, fit, reveal, None, on_event);
        let buttons = mem::take(&mut args.children);
        let scene = with_controls(theme, &camera, t!("show-all"), show_all, buttons, scene);
        Ok(match args.press_later("onPaste").map(Rc::new) {
            Some(paste) => handles(&handlers, Handled::Paste, &paste, scene),
            None => scene,
        })
    })
}

fn layer(args: &NodeArgs, layer: &Data) -> Option<Layer> {
    let number = |name, or| layer.get(name).as_f64().unwrap_or(or) as f32;
    let is = |name| layer.get(name).as_bool() == Some(true);
    // The host's `entry.js` makes them bytes.
    let Data::Bytes(points) = layer.get("points") else {
        return None;
    };
    let point = |bytes: &[u8; 4]| Some(f32::from_le_bytes(*bytes)).filter(|n| n.is_finite());
    let points = points.as_chunks().0.iter().map(point);
    let points = points.collect::<Option<Vec<_>>>()?;
    let kind = layer.get("type").as_str()?;
    let opacity = match layer.get("opacity") {
        Data::Nil => 1.0,
        opacity => opacity.as_f64().filter(|it| (0.0..=1.0).contains(it))? as f32,
    };
    let color = match layer.get("color") {
        Data::Nil if kind == "rects" => None,
        Data::Map(color) if kind == "texts" => {
            Some(text_on(args.palette(color.get("on")?.as_str()?)?))
        }
        name => Some(args.palette(name.as_str()?)?),
    };
    let color = color.map(|color| color.alpha(opacity));
    let targets = Targets {
        ids: match layer.get("ids") {
            Data::Nil => Vec::new(),
            ids => list(ids, scene_id)?,
        },
        drag: layer.get("drag").as_bool() != Some(false),
    };
    Some(match kind {
        "rects" => Layer::Rects {
            rects: points.as_chunks().0.to_vec(),
            targets,
            radius: number("radius", 0.0),
            color,
            border: match layer.get("border") {
                Data::Nil => None,
                border => Some((
                    border.get("width").as_f64().unwrap_or(1.0) as f32,
                    args.palette(border.get("color").as_str()?)?.alpha(opacity),
                )),
            },
            dashed: layer.get("border").get("dashed").as_bool() == Some(true),
        },
        "curves" => Layer::Curves {
            curves: points.as_chunks().0.to_vec(),
            targets,
            width: number("width", 1.0),
            color: color?,
        },
        "triangles" => Layer::Triangles {
            triangles: points.as_chunks().0.to_vec(),
            color: color?,
        },
        "texts" => Layer::Texts {
            points: points.as_chunks().0.to_vec(),
            texts: list(layer.get("texts"), text)?,
            style: TextStyle {
                italic: is("italic"),
                ..TextStyle::new(number("size", 13.0), if is("bold") { 600.0 } else { 400.0 })
            },
            width: number("width", 240.0),
            color: color?,
            strikethrough: is("strikethrough"),
            hides: false,
            edge: None,
        },
        _ => return None,
    })
}

/// An id as a plugin gives it, a text or a list of texts, for the scene, which knows only texts: it
/// becomes JSON, so that [`given_id`] can tell them apart.
pub fn scene_id(id: &Data) -> Option<String> {
    let id = match id {
        Data::List(ids) if !ids.is_empty() => json!(list(id, text)?),
        id => json!(text(id)?),
    };
    Some(id.to_string())
}

fn given_id(id: &str) -> Data {
    match serde_json::from_str::<Vec<String>>(id) {
        Ok(ids) => Data::List(ids.into_iter().map(Data::String).collect()),
        Err(_) => Data::String(serde_json::from_str(id).expect("the JSON of a text")),
    }
}

/// Those of an id, or none.
fn texts(id: &Data) -> Vec<String> {
    list(id, text).unwrap_or_else(|| text(id).into_iter().collect())
}

fn text(data: &Data) -> Option<String> {
    data.as_str().map(str::to_owned)
}

fn numbers(data: &Data) -> Option<Vec<f32>> {
    let number = |number: &Data| Some(number.as_f64()? as f32).filter(|n| n.is_finite());
    list(data, number)
}

fn list<T>(data: &Data, item: impl Fn(&Data) -> Option<T>) -> Option<Vec<T>> {
    let Data::List(items) = data else {
        return None;
    };
    items.iter().map(item).collect()
}

/// An event of a view or a section.
fn on_event(
    plugin: &str,
    state: &mut dyn Any,
    mut tx: Option<&mut Tx>,
    run: &mut dyn FnMut(Option<&mut Tx>),
) {
    let nesso = state.downcast_mut::<Nesso>().expect("the window's state");
    let Phase::Open(storage) = &nesso.phase else {
        return;
    };
    let run = || run(tx.as_deref_mut());
    let plugins = nesso.plugins.clone();
    let asked = match plugins.event(plugin, storage, run) {
        Ok(asked) => asked,
        Err(problem) => {
            // The rest of a drag would fail too, at every movement.
            nesso.camera.let_go();
            nesso.refused = Some(format!("{plugin}: {problem}"));
            return;
        }
    };
    let changes = !asked.commands.is_empty();
    let run = |storage: &mut Storage, person: &Caller| {
        plugins.run_all(plugin, asked.commands, person, storage)
    };
    if changes && nesso.change(run).is_none() {
        return;
    }
    let Some(select) = asked.select else { return };
    details::select(nesso, select.ids);
    if let Some(tx) = tx.filter(|_| select.rename) {
        details::rename(nesso, tx);
    }
}
