//! What connects plugins to Nesso: those that come with the program, what their views are made of,
//! and what their events do.

use crate::{details, window::Nesso, window::Phase};
use nesso_host::{Caller, Plugins, Sources, storage::Storage};
use nesso_ui::components::scene::{
    Action, Camera, DragPhase, Layer, SceneEvent, Targets, scene, with_controls,
};
use nesso_ui::{chosen_color, text_on, theme};
use rune::{Color, TextStyle, Tx};
use rune_psychoscript::{Data, HostNode, NodeArgs, ScriptOptions};
use serde_json::json;
use std::{any::Any, rc::Rc};

/// None enabled yet. All their scenes share one camera, because only one is shown at a time.
pub fn none(camera: Rc<Camera>) -> Plugins {
    let options = ScriptOptions::new()
        .palette(Rc::new(color))
        .node(scene_node(camera));
    Plugins::new(options, on_event)
}

/// What the button over the map and the graph does.
pub const SHOW_ALL: &str = "Show everything";

/// The plugin that comes with the program. Nothing else tells it from the others.
pub fn bundled() -> Sources {
    Sources::new()
        .with(
            "package.json",
            include_str!("../../../plugins/maps/package.json"),
        )
        .with("init.js", include_str!("../../../plugins/maps/init.js"))
        .with("curves.js", include_str!("../../../plugins/maps/curves.js"))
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

/// `ui.scene`.
fn scene_node(camera: Rc<Camera>) -> HostNode {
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
             radius, border: { width, color }, ids, drag }, { type: \"curves\", points: [x1, y1, \
             cx1, cy1, cx2, cy2, x2, y2, …], width, color, ids, drag }, { type: \"triangles\", \
             points: [x1, y1, x2, y2, x3, y3, …], color }, or { type: \"texts\", points: [x, \
             y, …], texts, width, color, size, bold, italic, strikethrough }; its points are \
             finite numbers, and its color is background, surface, text, muted, border, line, \
             primary, neutral, sand, peach, rose, sage, mint, sky, lavender, or \"#rrggbb\", which \
             only rects can leave out; that of texts can also be { on: color }, to be readable on \
             it; each of its ids is a text, or a list of texts for a shape that stands \
             for several records",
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
        Ok(with_controls::<Nesso>(theme, &camera, SHOW_ALL, scene))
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
    let color = match layer.get("color") {
        Data::Nil if kind == "rects" => None,
        Data::Map(color) if kind == "texts" => {
            Some(text_on(args.palette(color.get("on")?.as_str()?)?))
        }
        name => Some(args.palette(name.as_str()?)?),
    };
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
                    args.palette(border.get("color").as_str()?)?,
                )),
            },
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
fn scene_id(id: &Data) -> Option<String> {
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

/// An event of a plugin's view.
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
    let asked = plugins.event(plugin, storage, run);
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
        tx.focus_when_shown(details::NAME, false);
    }
}
