//! What connects plugins to Nesso: those that come with the program, what their views are made of,
//! and what their events do.

use crate::{details, window::Nesso, window::Phase};
use nesso_host::{Plugins, Request, Sources};
use nesso_ui::components::scene::{Action, Camera, DragPhase, Layer, SceneEvent, scene};
use nesso_ui::theme;
use rune::{Color, TextStyle, Tx};
use rune_psychoscript::{Data, HostNode, NodeArgs, ScriptOptions};
use std::{any::Any, rc::Rc};

/// None enabled yet.
pub fn none() -> Plugins {
    let options = ScriptOptions::new()
        .palette(Rc::new(color))
        .node(scene_node());
    Plugins::new(options, on_event)
}

/// The plugin that comes with the program. Nothing else tells it from the others.
pub fn bundled() -> Sources {
    Sources::new()
        .with(
            "package.json",
            include_str!("../../../plugins/maps/package.json"),
        )
        .with("init.js", include_str!("../../../plugins/maps/init.js"))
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
        "primary" => c.bg_icon_button_contrast,
        _ => return None,
    })
}

/// `ui.scene`. All scenes share one camera, because only one is shown at a time.
fn scene_node() -> HostNode {
    let camera = Rc::<Camera>::default();
    HostNode::new("scene", move |args| {
        let layers = match args.data("layers") {
            Some(Data::List(layers)) => layers,
            _ => Vec::new(),
        };
        let layers = layers.iter().map(|data| layer(args, data));
        let layers = layers.collect::<Option<_>>().ok_or(
            "ui.scene: a layer is { type: \"rects\", points: [x, y, width, height, …], color, \
             radius, ids } or { type: \"texts\", points: [x, y, …], texts, width, color, size }, \
             and its color is background, surface, text, muted, border, or primary",
        )?;
        let reveal = args.data("reveal");
        let reveal = reveal.and_then(|reveal| numbers(&reveal)?.try_into().ok());
        let (click, drag) = (args.press_later("onClick"), args.press_later("onDrag"));
        let on_event = move |nesso: &mut Nesso, event: SceneEvent, tx: &mut Tx| {
            let number = |n: f32| Data::Number(n.into());
            let id = event.id.map_or(Data::Nil, Data::String);
            let [x, y] = event.at.map(number);
            let mut fields = vec![("id", id), ("x", x), ("y", y)];
            let handler = match event.action {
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
        Ok(scene(theme, &camera, layers, fit, reveal, on_event))
    })
}

fn layer(args: &NodeArgs, layer: &Data) -> Option<Layer> {
    let number = |name, or| layer.get(name).as_f64().unwrap_or(or) as f32;
    let text = |data: &Data| data.as_str().map(str::to_owned);
    let points = numbers(layer.get("points"))?;
    let color = args.palette(layer.get("color").as_str()?)?;
    Some(match layer.get("type").as_str()? {
        "rects" => Layer::Rects {
            rects: points.as_chunks().0.to_vec(),
            ids: list(layer.get("ids"), text).unwrap_or_default(),
            radius: number("radius", 0.0),
            color,
        },
        "texts" => Layer::Texts {
            points: points.as_chunks().0.to_vec(),
            texts: list(layer.get("texts"), text)?,
            style: TextStyle::new(number("size", 13.0), 400.0),
            width: number("width", 240.0),
            color,
        },
        _ => return None,
    })
}

fn numbers(data: &Data) -> Option<Vec<f32>> {
    list(data, |number| number.as_f64().map(|number| number as f32))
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
    for request in nesso.plugins.event(plugin, storage, run) {
        match request {
            Request::Run { command, params } => {
                if nesso.run(&command, params).is_none() {
                    return;
                }
            }
            Request::Select { id, rename } => {
                details::select(nesso, id);
                if let Some(tx) = tx.as_deref_mut().filter(|_| rename) {
                    tx.focus_when_shown(details::NAME, false);
                }
            }
        }
    }
}
