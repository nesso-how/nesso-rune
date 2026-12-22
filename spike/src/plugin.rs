//! A renderer plugin: a sandboxed PsychoScript module draws the graph with `ui.scene`, a host node
//! that knows shapes and text in world coordinates, not concepts. The host owns the camera and
//! hit-testing, and reports drags on the scene's hit shapes to the plugin by index.

use crate::{
    core::Operation,
    graph::{
        Overview, clicked,
        layout::{Bubble, Simulation},
    },
};
use rune::{
    Align, Color, Cx, Drag, El, LineCap, Phase, Shape, TextStyle, Tx, canvas, el, hex, text,
};
use rune_headless::{WheelMode, ZoomPan, ZoomPanGeom, ZoomPanView};
use rune_psychoscript::{
    Data, DirectArgs, Host, HostCtx, HostNode, JsResult, NodeArgs, Press, Script, ScriptOptions,
    Sources, Val,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

/// An undrawn shape whose drags the scene reports to the plugin, in world coordinates.
enum Hit {
    Circle([f32; 3]),
    Rect([f32; 4]),
}

impl Hit {
    fn contains(&self, [x, y]: [f32; 2]) -> bool {
        match *self {
            Hit::Circle([hx, hy, r]) => (hx - x).powi(2) + (hy - y).powi(2) <= r * r,
            Hit::Rect([hx, hy, w, h]) => (hx..=hx + w).contains(&x) && (hy..=hy + h).contains(&y),
        }
    }
}

/// What the last built scene tells the host.
#[derive(Default)]
struct Built {
    /// World rect `[x, y, w, h]`.
    bounds: Cell<[f32; 4]>,
    /// Topmost last.
    hits: RefCell<Vec<Hit>>,
    on_drag: RefCell<Option<Press>>,
    /// The scene's `fit` value, and whether it changed since the host last fitted the camera.
    fit: RefCell<String>,
    refit: Cell<bool>,
}

pub struct Plugin {
    pub script: Script,
    built: Rc<Built>,
    /// World rect the camera fits, held while the user moves or zooms.
    frame: Cell<[f32; 4]>,
    dragged: Option<usize>,
    pub camera: ZoomPan,
    /// Edits the plugin asked for through `@nesso/document`, for the host to apply.
    operations: Rc<RefCell<Vec<Operation>>>,
    /// The concept IRI the plugin last asked to open.
    selected: Rc<RefCell<Option<String>>>,
}

impl Plugin {
    /// Runs `plugins/<name>/init.js`, reloading it when a file there changes.
    pub fn new(name: &str) -> Self {
        let dir = format!("{}/plugins/{name}", env!("CARGO_MANIFEST_DIR"));
        let built = Rc::new(Built::default());
        let operations = Rc::new(RefCell::new(Vec::new()));
        let queue = operations.clone();
        let selected = Rc::new(RefCell::new(None));
        let select = selected.clone();
        let options = ScriptOptions::new()
            .setup(move |host| {
                force(host)?;
                document(host, queue.clone(), select.clone())
            })
            .node(scene(built.clone()))
            .on_log(|level, line| eprintln!("plugin {level:?}: {line}"));
        let sources = Sources::from_dir(&dir).unwrap_or_else(|_| Sources::new());
        let script = Script::with_options(name, sources, options);
        if let Err(error) = script.watch(&dir) {
            eprintln!("plugin: not watching {dir}: {error}");
        }
        Self {
            script,
            built,
            frame: Cell::default(),
            dragged: None,
            camera: ZoomPan::new().with_wheel_mode(WheelMode::Zoom),
            operations,
            selected,
        }
    }

    pub fn take_selected(&self) -> Option<String> {
        self.selected.take()
    }

    pub fn take_operations(&self) -> Vec<Operation> {
        self.operations.take()
    }

    /// Fits the camera to the scene again once its `fit` value changes; returns whether it did.
    pub fn refit(&mut self, tx: &mut Tx) -> bool {
        let refit = self.built.refit.take();
        if refit {
            self.camera.fit(tx);
        }
        refit
    }

    /// Hands the plugin the document.
    pub fn load(&self, overview: &Overview) {
        let graph = overview.graph();
        let concepts = graph
            .concepts
            .iter()
            .map(|concept| {
                map([
                    ("id", concept.id.as_str().into()),
                    ("label", concept.label.as_str().into()),
                ])
            })
            .collect();
        let relations = graph
            .relations
            .iter()
            .map(|relation| {
                map([
                    ("source", (relation.source as i64).into()),
                    ("target", (relation.target as i64).into()),
                    ("label", graph.types[relation.kind].label.as_str().into()),
                ])
            })
            .collect();
        let maps = graph
            .maps
            .iter()
            .map(|concept_map| {
                let members = concept_map
                    .members
                    .iter()
                    .map(|member| {
                        let color = member.color.as_deref().map_or(Data::Nil, Data::from);
                        map([
                            ("concept", (member.concept as i64).into()),
                            ("x", member.position[0].into()),
                            ("y", member.position[1].into()),
                            ("color", color),
                            ("bold", member.bold.into()),
                            ("italic", member.italic.into()),
                        ])
                    })
                    .collect();
                let bends = concept_map
                    .bends
                    .iter()
                    .map(|&(relation, bend)| {
                        Data::List(vec![(relation as i64).into(), bend.into()])
                    })
                    .collect();
                map([
                    ("id", concept_map.id.as_str().into()),
                    ("name", concept_map.name.as_str().into()),
                    ("members", Data::List(members)),
                    ("bends", Data::List(bends)),
                ])
            })
            .collect();
        let document = map([
            ("concepts", Data::List(concepts)),
            ("relations", Data::List(relations)),
            ("maps", Data::List(maps)),
        ]);
        if let Err(error) = self.script.query("load", [document]) {
            eprintln!("plugin: {error}");
        }
    }

    pub fn view<S: 'static>(&self, cx: &Cx<S>, viewport: [f32; 2]) -> El {
        let scene = self.script.view(cx);
        let [x, y, ..] = self.built.bounds.get();
        if self.camera.fitted() {
            self.frame.set(self.built.bounds.get());
        }
        let [fx, fy, w, h] = self.frame.get();
        let (scale, [left, top]) = self.camera.measure(ZoomPanGeom {
            content: [w, h],
            padding: 36.0,
            min_scale: 0.001,
            ..ZoomPanGeom::unbounded(viewport)
        });
        let bg = hex(if cx.system_dark() {
            "#17181b"
        } else {
            "#fafafb"
        })
        .unwrap();
        el().w_full()
            .h_full()
            .fill(bg)
            .clip_rounded(0.0)
            .child(
                scene
                    .absolute(left + (x - fx) * scale, top + (y - fy) * scale)
                    .origin(0.0, 0.0)
                    .scale(scale)
                    .live_offset(self.camera.pan_live_binding()),
            )
            // The plugin's own controls, from its `toolbar(view)` export (`null` for none), beside the
            // app's.
            .child(self.script.surface(cx, "toolbar").absolute(236.0, 16.0))
    }

    fn world(&self, at: [f32; 2]) -> [f32; 2] {
        let [x, y] = self.camera.screen_to_world(at);
        let [fx, fy, ..] = self.frame.get();
        [x + fx, y + fy]
    }

    /// Pans on empty space; on a hit shape, returns the plugin's `onDrag` with
    /// `{ phase, index, x, y, cancelled, click }` in world coordinates for the caller to run.
    pub fn drag(&mut self, drag: &Drag, tx: &mut Tx) -> Option<(Press, Vec<(&'static str, Data)>)> {
        let [x, y] = self.world([drag.x, drag.y]);
        if drag.phase == Phase::Down {
            self.dragged = self
                .built
                .hits
                .borrow()
                .iter()
                .rposition(|hit| hit.contains([x, y]));
        }
        let Some(index) = self.dragged else {
            self.camera.handle_drag(drag, tx);
            return None;
        };
        // Hold the projection while a drag changes the scene's bounds under the pointer. A
        // press without a move keeps the fit, so a scene it rebuilds is fitted again.
        if drag.phase == Phase::Move && self.camera.fitted() {
            let (scale, pan) = self.camera.resolved();
            self.camera.set_view(ZoomPanView::Held { scale, pan }, tx);
        }
        let phase = match drag.phase {
            Phase::Down => "down",
            Phase::Up => {
                self.dragged = None;
                "up"
            }
            _ => "move",
        };
        let press = self.built.on_drag.borrow().clone()?;
        Some((
            press,
            vec![
                ("phase", phase.into()),
                ("index", (index as i64).into()),
                ("x", f64::from(x).into()),
                ("y", f64::from(y).into()),
                ("cancelled", drag.cancelled().into()),
                ("click", clicked(drag).into()),
            ],
        ))
    }
}

fn list(ctx: &HostCtx<'_>, value: Val) -> Vec<Val> {
    (0..ctx.array_len(value).unwrap_or(0))
        .filter_map(|i| ctx.array_get(value, i))
        .collect()
}

/// A force simulation and the positions from before its first pin.
type Force = (Simulation, Option<Vec<Bubble>>);

/// `require("@nesso/force")`: the host's d3-style force layout. `force.simulation(ids, links)`
/// takes node ids, which seed the start so a graph lays out the same way every time, and links
/// as a flat `[source, target, …]` index array. It returns an object with:
/// - `settle()`: ticks to rest; `tick()`: one step, returning whether it is still moving;
/// - `positions()`: `[x, y, r, …]` per node;
/// - `pin(i, x, y)`: holds node `i` there and keeps the layout warm, as d3's `fx`/`fy` with
///   `alphaTarget(0.3)`; `release()` lets go; `cancel()` also puts every node back where it was
///   before the first pin.
fn force(host: &mut Host<'_>) -> JsResult<()> {
    let ctx = host.ctx();
    let simulation = ctx.new_local_fn("simulation", |ctx, args| {
        let ids: Vec<_> = list(ctx, args.get(0))
            .into_iter()
            .map(|id| ctx.as_str(id).unwrap_or_default())
            .collect();
        let indices: Vec<_> = list(ctx, args.get(1))
            .into_iter()
            .map(|index| index.as_f64().map_or(usize::MAX, |index| index as usize))
            .collect();
        let edges: Vec<_> = indices
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[s, t]| (s, t))
            .collect();
        let force: Rc<RefCell<Force>> = Rc::new(RefCell::new((
            Simulation::new(ids.iter().map(String::as_str), &edges),
            None,
        )));
        let object = ctx.new_object(6);
        let mut method = |name: &str, f: fn(&mut Force, DirectArgs<'_>) -> Val| {
            let force = force.clone();
            let function =
                ctx.new_local_fn(name, move |_, args| Ok(f(&mut force.borrow_mut(), args)));
            ctx.obj_set_str(object, name, function);
        };
        method("settle", |(simulation, _), _| {
            simulation.settle();
            Val::UNDEFINED
        });
        method("tick", |(simulation, _), _| {
            simulation.tick();
            Val::bool(simulation.active())
        });
        method("pin", |(simulation, before), args| {
            let number = |i| args.get(i).as_f64().unwrap_or(f64::NAN);
            let index = number(0);
            let at = [number(1), number(2)];
            if index >= 0.0
                && (index as usize) < simulation.bubbles.len()
                && at.iter().all(|n| n.is_finite())
            {
                before.get_or_insert_with(|| simulation.bubbles.clone());
                simulation.pin(index as usize, at);
            }
            Val::UNDEFINED
        });
        method("release", |(simulation, before), _| {
            *before = None;
            simulation.release();
            Val::UNDEFINED
        });
        method("cancel", |(simulation, before), _| {
            match before.take() {
                Some(bubbles) => simulation.cancel(bubbles),
                None => simulation.release(),
            }
            Val::UNDEFINED
        });
        let positions = {
            let force = force.clone();
            ctx.new_local_fn("positions", move |ctx, _| {
                let values: Vec<_> = force
                    .borrow()
                    .0
                    .bubbles
                    .iter()
                    .flat_map(|bubble| [bubble.x, bubble.y, bubble.radius])
                    .map(Val::num)
                    .collect();
                Ok(ctx.new_array_from(&values))
            })
        };
        ctx.obj_set_str(object, "positions", positions);
        Ok(object)
    });
    let module = ctx.new_object(1);
    ctx.obj_set_str(module, "simulation", simulation);
    host.register_module("@nesso/force", module);
    Ok(())
}

/// `require("@nesso/document")`: `apply(operation)` queues an edit, which the host applies to
/// the document after the plugin's handler returns, then hands every plugin the new document
/// through `load`. Returns whether it knows the operation; so far only
/// `{ kind: "concept.position", map, id, value: { x, y } }`, with the map and concept IRIs.
/// `select(id)` opens a concept's note in the host.
fn document(
    host: &mut Host<'_>,
    queue: Rc<RefCell<Vec<Operation>>>,
    selected: Rc<RefCell<Option<String>>>,
) -> JsResult<()> {
    let ctx = host.ctx();
    let apply = ctx.new_local_fn("apply", move |ctx, args| {
        let operation = args.get(0);
        let text = |key| ctx.obj_get_str(operation, key).and_then(|v| ctx.as_str(v));
        let value = ctx.obj_get_str(operation, "value");
        let number = |key| value.and_then(|v| ctx.obj_get_str(v, key)?.as_f64());
        let fields = (
            text("kind"),
            text("map"),
            text("id"),
            number("x"),
            number("y"),
        );
        let known = match fields {
            (Some(kind), Some(map), Some(concept), Some(x), Some(y))
                if kind == "concept.position" =>
            {
                let at = [x, y];
                queue
                    .borrow_mut()
                    .push(Operation::Position { map, concept, at });
                true
            }
            _ => false,
        };
        Ok(Val::bool(known))
    });
    let select = ctx.new_local_fn("select", move |ctx, args| {
        *selected.borrow_mut() = ctx.as_str(args.get(0));
        Ok(Val::UNDEFINED)
    });
    let module = ctx.new_object(2);
    ctx.obj_set_str(module, "apply", apply);
    ctx.obj_set_str(module, "select", select);
    host.register_module("@nesso/document", module);
    Ok(())
}

fn map<const N: usize>(fields: [(&str, Data); N]) -> Data {
    Data::Map(BTreeMap::from(
        fields.map(|(key, value)| (key.to_owned(), value)),
    ))
}

/// Little-endian `f32`s from a `Uint8Array` over a `Float32Array`'s buffer.
fn floats(layer: &BTreeMap<String, Data>, key: &str) -> Vec<f32> {
    match layer.get(key) {
        Some(Data::Bytes(bytes)) => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
        _ => Vec::new(),
    }
}

/// `ui.scene({ layers, onDrag, fit })`; when the `fit` string changes, the host fits the camera
/// to the scene again. Each layer draws one kind of shape in one style, with its
/// geometry packed as `f32`s in `points` (a `Uint8Array` view of a `Float32Array`):
/// - `{ type: "lines", points: [x1, y1, x2, y2, …], width, color }`
/// - `{ type: "triangles", points: [x1, y1, x2, y2, x3, y3, …], color }`
/// - `{ type: "circles", points: [x, y, r, …], color }`
/// - `{ type: "rects", points: [x, y, w, h, …], radius, color }`
/// - `{ type: "texts", points: [x, y, …], texts: "one\ntwo…", size, weight, width, color, halo }`,
///   centred on `x` with the top at `y`, truncated to `width` (240 by default), above every
///   shape; `italic: true` slants it, and a `key` keeps each text's identity when layers
///   reorder
/// - `{ type: "hits", points: [x, y, r, …] }` or `{ type: "hits", shape: "rect", points: [x, y,
///   w, h, …] }`: undrawn shapes that `onDrag` reports by index, counted across hit layers.
fn scene(built: Rc<Built>) -> HostNode {
    HostNode::new("scene", move |args: &mut NodeArgs| {
        let Some(Data::List(layers)) = args.data("layers") else {
            return Err("ui.scene needs a layers array".into());
        };
        *built.on_drag.borrow_mut() = args.press_later("onDrag");
        if let Some(Data::String(fit)) = args.data("fit")
            && *built.fit.borrow() != fit
        {
            built.fit.replace(fit);
            built.refit.set(true);
        }
        let layers: Vec<_> = layers
            .iter()
            .filter_map(|layer| match layer {
                Data::Map(fields) => {
                    let kind = match fields.get("type") {
                        Some(Data::String(kind)) => kind.clone(),
                        _ => String::new(),
                    };
                    Some((kind, fields, floats(fields, "points")))
                }
                _ => None,
            })
            .collect();

        let mut rect = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        let mut extend = |[x0, y0, x1, y1]: [f32; 4]| {
            rect = [
                rect[0].min(x0),
                rect[1].min(y0),
                rect[2].max(x1),
                rect[3].max(y1),
            ];
        };
        let mut hits = Vec::new();
        for (kind, layer, points) in &layers {
            match kind.as_str() {
                "lines" | "triangles" => {
                    for [x, y] in points.as_chunks::<2>().0 {
                        extend([*x, *y, *x, *y]);
                    }
                }
                "circles" => {
                    for [x, y, r] in points.as_chunks::<3>().0 {
                        extend([x - r, y - r, x + r, y + r]);
                    }
                }
                "rects" => {
                    for [x, y, w, h] in points.as_chunks::<4>().0 {
                        extend([*x, *y, x + w, y + h]);
                    }
                }
                "texts" => {
                    let size = number(layer.get("size"));
                    let half = text_width(layer) / 2.0;
                    for [x, y] in points.as_chunks::<2>().0 {
                        extend([x - half, *y, x + half, y + 1.5 * size]);
                    }
                }
                "hits" if matches!(layer.get("shape"), Some(Data::String(shape)) if shape == "rect") =>
                {
                    hits.extend(points.as_chunks::<4>().0.iter().copied().map(Hit::Rect));
                }
                "hits" => hits.extend(points.as_chunks::<3>().0.iter().copied().map(Hit::Circle)),
                _ => {}
            }
        }
        *built.hits.borrow_mut() = hits;
        let [left, top, right, bottom] = rect;
        if left > right {
            built.bounds.set([0.0; 4]);
            return Ok(el());
        }
        built.bounds.set([left, top, right - left, bottom - top]);

        let at = |x: f32, y: f32| [x - left, y - top];
        // Shapes share one canvas; Rune draws text above it whatever the layer order.
        let mut shape = Shape::new();
        let mut labels = Vec::new();
        for (kind, layer, points) in &layers {
            let color = match layer.get("color") {
                Some(Data::String(value)) => hex(value),
                _ => None,
            };
            let color = color.unwrap_or(Color::TRANSPARENT);
            match kind.as_str() {
                "lines" => {
                    let width = number(layer.get("width")).max(0.1);
                    for [x1, y1, x2, y2] in points.as_chunks::<4>().0 {
                        shape =
                            shape.line(at(*x1, *y1), at(*x2, *y2), width, LineCap::Round, color);
                    }
                }
                "triangles" => {
                    for [x1, y1, x2, y2, x3, y3] in points.as_chunks::<6>().0 {
                        shape = shape.fill([at(*x1, *y1), at(*x2, *y2), at(*x3, *y3)], color);
                    }
                }
                "circles" => {
                    for [x, y, r] in points.as_chunks::<3>().0 {
                        let [x, y] = at(*x, *y);
                        shape = shape.rounded_rect([x - r, y - r, 2.0 * r, 2.0 * r], *r, color);
                    }
                }
                "rects" => {
                    let radius = number(layer.get("radius"));
                    for [x, y, w, h] in points.as_chunks::<4>().0 {
                        let [x, y] = at(*x, *y);
                        let radius = radius.min(w / 2.0).min(h / 2.0);
                        shape = shape.rounded_rect([x, y, *w, *h], radius, color);
                    }
                }
                "texts" => {
                    let Some(Data::String(texts)) = layer.get("texts") else {
                        continue;
                    };
                    let size = number(layer.get("size")).max(1.0);
                    let weight = match number(layer.get("weight")) {
                        0.0 => 400.0,
                        weight => weight,
                    };
                    let width = text_width(layer);
                    let style = TextStyle::new(size, weight);
                    let italic = matches!(layer.get("italic"), Some(Data::Bool(true)));
                    let halo = match layer.get("halo") {
                        Some(Data::String(value)) => hex(value),
                        _ => None,
                    };
                    let key = match layer.get("key") {
                        Some(Data::String(key)) => Some(key),
                        _ => None,
                    };
                    let items = points.as_chunks::<2>().0.iter().zip(texts.split('\n'));
                    for (i, ([x, y], content)) in items.enumerate() {
                        let [x, y] = at(*x, *y);
                        let mut label = text(content)
                            .absolute(x - width / 2.0, y)
                            .w(width)
                            .align(Align::Center)
                            .truncate()
                            .font(if italic { style.italic() } else { style })
                            .color(color);
                        if let Some(key) = key {
                            label = label.key(format!("{key}:{i}"));
                        }
                        if let Some(halo) = halo {
                            label = label.text_stroke(2.0 * size / 12.0, halo);
                        }
                        labels.push(label);
                    }
                }
                _ => {}
            }
        }
        // The scene is rebuilt whole on every change and its shapes jump, so its texts must too.
        Ok(el()
            .size(right - left, bottom - top)
            .instant_changes()
            .child(canvas(shape).absolute(0.0, 0.0).w_full().h_full())
            .children(labels))
    })
}

fn number(value: Option<&Data>) -> f32 {
    match value {
        Some(Data::Number(n)) => *n as f32,
        Some(Data::Integer(n)) => *n as f32,
        _ => 0.0,
    }
}

fn text_width(layer: &BTreeMap<String, Data>) -> f32 {
    match number(layer.get("width")) {
        0.0 => 240.0,
        width => width,
    }
}
