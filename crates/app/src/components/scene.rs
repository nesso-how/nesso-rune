//! The `Scene` that a view can be.

use super::{function, written};
use crate::{
    details,
    plugins::{Handled, Handlers, handles},
    window::{Nesso, show_all},
};
use nesso_ui::components::scene::{
    Action, Camera, DragPhase, Layer, SceneEvent, Targets, scene, with_controls,
};
use nesso_ui::{t, text_on, theme};
use rune::{TextStyle, Tx, el};
use rune_psychoscript::{Data, HostNode, NodeArgs, Prop};
use serde_json::json;
use std::{cell::Cell, mem, rc::Rc};

thread_local! {
    /// While a view is drawn for a picture, the layers of its scene, once it has them.
    static PICTURE: Cell<Option<Option<Vec<Layer>>>> = const { Cell::new(None) };
}

/// The layers of the scene that this draws, which is then empty, or none if it isn't a scene.
pub fn layers_of<T>(draw: impl FnOnce() -> T) -> (T, Option<Vec<Layer>>) {
    PICTURE.set(Some(None));
    let drawn = draw();
    (drawn, PICTURE.take().flatten())
}

pub fn node(camera: Rc<Camera>, handlers: Handlers) -> HostNode {
    HostNode::new("Scene", move |args| {
        // The host's `entry.js` adds it as the last value.
        if !matches!(args.get("whole"), Some(Prop::Data(Data::List(_)))) {
            return Err(
                "it is too large; draw less, or put what has one style in one layer".into(),
            );
        }
        let layers = match args.get("layers") {
            Some(Prop::Data(Data::List(layers))) => layers.iter(),
            _ => return Err("its layers are a list".into()),
        };
        let layers = layers.map(|data| layer(args, data));
        let layers = layers.collect::<Option<_>>().ok_or(
            "a layer is { type: \"rects\", points: [x, y, width, height, …], color, radius, \
             border: { width, color, dashed }, ids, drag }, { type: \"curves\", points: [x1, y1, \
             cx1, cy1, cx2, cy2, x2, y2, …], width, color, ids, drag }, { type: \"triangles\", \
             points: [x1, y1, x2, y2, x3, y3, …], color }, or { type: \"texts\", points: [x, y, \
             …], texts, width, color, size, bold, italic, strikethrough }; its points are finite \
             numbers, and its color is background, surface, text, muted, border, line, primary, \
             neutral, sand, peach, rose, sage, mint, sky, lavender, or \"#rrggbb\", which only \
             rects can leave out; that of texts can also be { on: color }, to be readable on it; \
             each of its ids is a text, or a list of texts for a shape that stands for several \
             records; its opacity, optional, is a number from 0 to 1; its other sizes are numbers, \
             and dashed, drag, bold, italic, and strikethrough are true or false",
        )?;
        if PICTURE.take().is_some() {
            PICTURE.set(Some(Some(layers)));
            return Ok(el());
        }
        let fit = written(args, "fit")?.unwrap_or_default();
        let rect = |prop: &Prop| match prop {
            Prop::Data(rect) => list(rect, number)?.try_into().ok(),
            _ => None,
        };
        let reveal = args
            .get("reveal")
            .map(|prop| rect(prop).ok_or("its reveal is [x, y, width, height]"));
        let reveal = reveal.transpose()?;
        let handler = |name| args.get(name).map(|_| function(args, name)).transpose();
        let (click, drag) = (handler("onClick")?, handler("onDrag")?);
        let paste = handler("onPaste")?;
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
        let theme = theme(args.dark());
        let scene = scene(theme, &camera, layers, &fit, reveal, None, on_event);
        let buttons = mem::take(&mut args.children);
        let scene = with_controls(theme, &camera, t!("show-all"), show_all, buttons, scene);
        Ok(match paste {
            Some(paste) => handles(&handlers, Handled::Paste, &paste, scene),
            None => scene,
        })
    })
}

fn layer(args: &NodeArgs, layer: &Data) -> Option<Layer> {
    let size = |name, usual| or(layer.get(name), usual, number);
    let is = |name| or(layer.get(name), false, Data::as_bool);
    // The host's `entry.js` makes them bytes.
    let Data::Bytes(points) = layer.get("points") else {
        return None;
    };
    let point = |bytes: &[u8; 4]| Some(f32::from_le_bytes(*bytes)).filter(|n| n.is_finite());
    let points = points.as_chunks().0.iter().map(point);
    let points = points.collect::<Option<Vec<_>>>()?;
    let kind = layer.get("type").as_str()?;
    let opacity = size("opacity", 1.0).filter(|it| (0.0..=1.0).contains(it))?;
    let color = match layer.get("color") {
        Data::Nil if kind == "rects" => None,
        Data::Map(color) if kind == "texts" => {
            Some(text_on(args.palette(color.get("on")?.as_str()?)?))
        }
        name => Some(args.palette(name.as_str()?)?),
    };
    let color = color.map(|color| color.alpha(opacity));
    let targets = Targets {
        ids: or(layer.get("ids"), Vec::new(), |ids| list(ids, scene_id))?,
        drag: or(layer.get("drag"), true, Data::as_bool)?,
    };
    Some(match kind {
        "rects" => Layer::Rects {
            rects: points.as_chunks().0.to_vec(),
            targets,
            radius: size("radius", 0.0)?,
            color,
            border: match layer.get("border") {
                Data::Nil => None,
                border => Some((
                    or(border.get("width"), 1.0, number)?,
                    args.palette(border.get("color").as_str()?)?.alpha(opacity),
                )),
            },
            dashed: or(layer.get("border").get("dashed"), false, Data::as_bool)?,
        },
        "curves" => Layer::Curves {
            curves: points.as_chunks().0.to_vec(),
            targets,
            width: size("width", 1.0)?,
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
                italic: is("italic")?,
                ..TextStyle::new(size("size", 13.0)?, if is("bold")? { 600.0 } else { 400.0 })
            },
            width: size("width", 240.0)?,
            color: color?,
            strikethrough: is("strikethrough")?,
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

fn number(data: &Data) -> Option<f32> {
    data.as_f64().map(|n| n as f32).filter(|n| n.is_finite())
}

/// The usual value, if there is none.
fn or<T>(data: &Data, usual: T, read: impl Fn(&Data) -> Option<T>) -> Option<T> {
    match data {
        Data::Nil => Some(usual),
        data => read(data),
    }
}

fn list<T>(data: &Data, item: impl Fn(&Data) -> Option<T>) -> Option<Vec<T>> {
    let Data::List(items) = data else {
        return None;
    };
    items.iter().map(item).collect()
}
