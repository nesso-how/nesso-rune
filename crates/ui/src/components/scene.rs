//! Rectangles, curves, arcs, and texts on a plane without edges, which the person moves and zooms.
//! The wheel and two fingers zoom around the pointer; dragging the empty space moves the plane, or
//! draws a rectangle with Shift.

mod picture;

pub use picture::Picture;

use super::{icon_button::icon_button, text_field::TextInput};
use crate::{Theme, icons, text_on, theme_on};
use rune::{
    Align, Color, Drag, El, LineCap, Live, LiveText, Path, Phase, Pixels, Shape, TextStyle,
    Transition, Tx, canvas, el, row, text,
};
use rune_kit::headless::{
    TextField,
    node_graph::distance_to_path,
    zoom_pan::{CanvasBounds, ZoomPanGeom},
};
use std::{
    cell::{Cell, RefCell},
    f32::consts::LN_2,
    rc::Rc,
};

/// Things of one style, over those of the layers before. Those with an id react to the pointer.
pub enum Layer {
    /// `[x, y, width, height]`. Without a color they aren't drawn, but still react.
    Rects {
        rects: Vec<[f32; 4]>,
        targets: Targets,
        radius: f32,
        color: Option<Color>,
        /// Its width and color, inside the rectangle.
        border: Option<(f32, Color)>,
        dashed: bool,
    },
    /// `[x, y]` of the start, of its control point, of that of the end, and of the end.
    Curves {
        curves: Vec<[f32; 8]>,
        targets: Targets,
        width: f32,
        color: Color,
    },
    /// `[x, y]` of the center, the radius, and the angles of the start and of the end, clockwise
    /// from the right.
    Arcs {
        arcs: Vec<[f32; 5]>,
        width: f32,
        color: Color,
    },
    /// `[x, y]` of each corner.
    Triangles {
        triangles: Vec<[f32; 6]>,
        color: Color,
    },
    /// Each centered on its point, and cut at `width`.
    Texts {
        points: Vec<[f32; 2]>,
        texts: Vec<String>,
        style: TextStyle,
        width: f32,
        color: Color,
        strikethrough: bool,
        /// Hidden where the zoom makes them too small to read.
        hides: bool,
        /// For texts over other shapes, an edge of this color around the letters. Past 100% they
        /// stay the same size, so they come apart, and keep this part of their height in place.
        edge: Option<(Color, f32)>,
    },
}

#[derive(Default)]
pub struct Targets {
    pub ids: Vec<String>,
    /// Otherwise a drag that starts there moves the plane.
    pub drag: bool,
}

/// What the pointer did, in points of the plane.
pub struct SceneEvent {
    /// None on the empty space.
    pub id: Option<String>,
    pub at: [f32; 2],
    pub action: Action,
}

pub enum Action {
    Click {
        double: bool,
    },
    /// A click with Shift, Cmd, or Ctrl.
    Toggle,
    /// The ids of the rectangles that are whole inside the one drawn with Shift.
    Enclose(Vec<String>),
    /// Only of what can be dragged.
    Drag {
        /// From where it started.
        by: [f32; 2],
        phase: DragPhase,
    },
}

pub enum DragPhase {
    Move,
    End,
    Cancel,
}

/// The part of the plane that is shown, kept by the caller. Moving it doesn't draw the scene again.
pub struct Camera {
    /// Whether it shows every rectangle, wherever they go, until the person moves it.
    follows: bool,
    moved: Cell<bool>,
    scale: Live<f32>,
    /// The opacity of the texts that hide.
    small: Live<f32>,
    /// The scale of the texts with an edge, over that of the plane.
    edged: Live<f32>,
    /// The same for [`field_over`], which is never smaller than at 100%.
    legible: Live<f32>,
    offset: Live<[f32; 2]>,
    /// The scale as a percentage.
    zoom: LiveText,
    /// What it shows to show everything.
    all: Cell<[f32; 4]>,
    /// Of the element.
    size: Cell<[f32; 2]>,
    /// Of its top left corner in the window.
    corner: Cell<[f32; 2]>,
    fitted: RefCell<String>,
    /// What to show as soon as the size is known.
    fitting: Cell<Option<[f32; 4]>>,
    revealed: Cell<Option<[f32; 4]>>,
    /// What the scene last drew: its rectangles, its curves, and where its texts are.
    boxes: RefCell<Rc<Vec<TargetBox>>>,
    lines: RefCell<Vec<TargetLine>>,
    texts: RefCell<Vec<([f32; 2], TextStyle)>>,
    /// Where [`field_over`] last was, at 100%.
    field: Cell<Option<[f32; 4]>>,
    /// The rectangle being drawn, in points of the element.
    drawn: Live<[f32; 4]>,
    gesture: RefCell<Gesture>,
    /// What the last click was on.
    clicked: RefCell<Option<String>>,
    hovered: RefCell<Option<String>>,
}

#[derive(Clone, Default)]
enum Gesture {
    #[default]
    None,
    /// It is a click until the pointer moves enough.
    Pressed(Option<Target>),
    /// With the offset it started from.
    Pan([f32; 2]),
    Enclose,
    Drag(String),
}

type TargetBox = ([f32; 4], Target);
type TargetLine = ([f32; 8], Target);

#[derive(Clone)]
struct Target {
    id: String,
    drag: bool,
    layer: usize,
    color: Option<Color>,
}

const MARGIN: f32 = 40.0;
/// The offset is that of the plane's origin from the top left of the element.
const PLANE: ZoomPanGeom = ZoomPanGeom {
    content: [0.0; 2],
    viewport: [0.0; 2],
    padding: MARGIN,
    min_scale: 0.2,
    max_scale: 2.0,
    grows: true,
    bounds: CanvasBounds::Unbounded,
};
/// A few concepts don't fill the window.
const MAX_FIT: f32 = 1.2;
/// Under this scale small texts hide.
const READABLE: f32 = 0.45;
/// How far the pointer can move in a click.
const STILL: f32 = 4.0;
/// How far from a curve a click still takes it, in points of the screen.
const REACH: f32 = 9.0;
/// Between the dots of the background, which are drawn at `SHARP` pixels per point.
const GAP: u32 = 20;
const SHARP: u32 = 4;
/// Where the rectangle isn't seen.
const NOWHERE: [f32; 4] = [-10.0, -10.0, 0.0, 0.0];
/// How far the background reaches.
const FAR: f32 = 20_000.0;

impl Default for Camera {
    fn default() -> Self {
        Self {
            follows: false,
            moved: Cell::default(),
            scale: Live::new(1.0),
            small: Live::new(1.0),
            edged: Live::new(1.0),
            legible: Live::new(1.0),
            offset: Live::new([0.0; 2]),
            zoom: LiveText::new("100%"),
            all: Cell::default(),
            size: Cell::default(),
            corner: Cell::default(),
            fitted: RefCell::default(),
            fitting: Cell::default(),
            revealed: Cell::default(),
            boxes: RefCell::default(),
            lines: RefCell::default(),
            texts: RefCell::default(),
            field: Cell::default(),
            drawn: Live::new(NOWHERE),
            gesture: RefCell::default(),
            clicked: RefCell::default(),
            hovered: RefCell::default(),
        }
    }
}

impl Camera {
    /// For what moves on its own: the caller says what to keep in view with [`Self::follow`]. It
    /// also stays where it is when the scene goes away and comes back.
    pub fn following() -> Self {
        Self {
            follows: true,
            ..Self::default()
        }
    }

    /// What to keep in view until the person moves the plane, and to go back to with
    /// [`Self::show_all`].
    pub fn follow(&self, rects: impl Iterator<Item = [f32; 4]>) {
        self.all.set(rects.reduce(around).unwrap_or_default());
    }

    /// Shows every rectangle again, from the next time the scene is drawn.
    pub fn refit(&self) {
        self.fitted.take();
        self.moved.set(false);
    }

    /// Gives up the drag in progress: the pointer does nothing more until it is pressed again.
    pub fn let_go(&self) {
        self.gesture.take();
    }

    /// The same at once, without drawing the scene.
    pub fn show_all(&self) {
        self.moved.set(false);
        self.fitting.set(Some(self.all.get()));
        self.fit();
    }

    fn set(&self, scale: f32, offset: [f32; 2]) {
        self.scale.set(scale);
        self.small.set(if scale < READABLE { 0.0 } else { 1.0 });
        self.edged.set(scale.recip().min(1.0));
        self.legible.set(scale.recip().max(1.0));
        self.offset.set(offset);
        self.zoom.set(format!("{:.0}%", scale * 100.0));
    }

    fn fit(&self) {
        let size @ [width, height] = self.size.get();
        if width * height == 0.0 {
            return;
        }
        let Some(rect) = self.fitting.take() else {
            return;
        };
        if self.follows {
            // The window can still change size.
            self.fitting.set(Some(rect));
        }
        let geometry = ZoomPanGeom {
            viewport: size,
            min_scale: 0.01,
            max_scale: MAX_FIT,
            ..PLANE
        };
        let (scale, [x, y]) = geometry.fit_rect(rect);
        self.set(scale, [width / 2.0 + x, height / 2.0 + y]);
    }

    /// From now on it is where the person put it.
    fn hold(&self) {
        self.moved.set(true);
        self.fitting.take();
    }

    /// Moves only as much as needed, and zooms out only if it doesn't fit.
    pub fn reveal(&self, rect @ [x, y, w, h]: [f32; 4]) {
        let (scale, size, mut offset) = (self.scale.get(), self.size.get(), self.offset.get());
        if (0..2).any(|i| [w, h][i] * scale > size[i] - 2.0 * MARGIN) {
            self.fitting.set(Some(rect));
            return self.fit();
        }
        for (i, (start, length)) in [(x, w), (y, h)].into_iter().enumerate() {
            let least = MARGIN - start * scale;
            let most = size[i] - MARGIN - (start + length) * scale;
            offset[i] = offset[i].min(most).max(least);
        }
        self.offset.set(offset);
    }

    /// What is at this point of the plane, or a line within `reach` of it.
    fn hit(&self, [x, y]: [f32; 2], reach: f32) -> Option<Target> {
        let (boxes, lines) = (self.boxes.borrow(), self.lines.borrow());
        let inside = |[left, top, w, h]: [f32; 4]| {
            (left..left + w).contains(&x) && (top..top + h).contains(&y)
        };
        let inside = boxes.iter().rfind(|(rect, _)| inside(*rect));
        let inside = inside.map(|(_, target)| target);
        // Only the lines over it, which are hard to click otherwise.
        let over = |target: &Target| inside.is_none_or(|inside| target.layer > inside.layer);
        let over = lines.iter().filter(|(_, target)| over(target));
        let near = over.map(|(points, target)| {
            let away = distance_to_path([x, y], &curve(*points, [0.0; 2]));
            (away, target)
        });
        let near = near.filter(|(away, _)| *away <= reach);
        let nearest = near.min_by(|(a, _), (b, _)| a.total_cmp(b));
        nearest.map(|(_, target)| target).or(inside).cloned()
    }

    /// Brings the shape with such an id into view, and gives where a click takes it in the window,
    /// or its middle if it is all covered. None if there isn't one, or no scene is on screen.
    pub fn place(&self, is_it: impl Fn(&str) -> bool) -> Option<[f32; 2]> {
        let (boxes, lines) = (self.boxes.borrow(), self.lines.borrow());
        let (is_it, is_there) = (&is_it, self.size.get()[0] > 0.0);
        let mut points = [0.5, 0.3, 0.7, 0.1, 0.9].into_iter().flat_map(|t| {
            let boxes = boxes.iter().filter(|(_, target)| is_it(&target.id));
            let boxes = boxes.map(move |([x, y, w, h], _)| [x + w * t, y + h * t]);
            let lines = lines.iter().filter(|(_, target)| is_it(&target.id));
            boxes.chain(lines.map(move |(points, _)| along(points, t)))
        });
        let taken = |at: &[f32; 2]| self.hit(*at, 0.5).is_some_and(|it| is_it(&it.id));
        let first = points.clone().next().filter(|_| is_there)?;
        let [x, y] = points.find(taken).unwrap_or(first);
        self.reveal([x, y, 0.0, 0.0]);
        let (scale, offset, corner) = (self.scale.get(), self.offset.get(), self.corner.get());
        Some([0, 1].map(|i| corner[i] + offset[i] + [x, y][i] * scale))
    }

    /// What the last click was on.
    pub fn clicked(&self) -> Option<String> {
        self.clicked.borrow().clone()
    }

    fn zoom(&self, at: [f32; 2], by: f32) {
        // It would change how far a drag has gone.
        if !matches!(*self.gesture.borrow(), Gesture::None) {
            return;
        }
        let scale = self.scale.get();
        // To show everything the plane can be smaller than that.
        let min_scale = PLANE.min_scale.min(scale);
        let geometry = ZoomPanGeom { min_scale, ..PLANE };
        let zoomed = geometry.zoom_about(scale, self.offset.get(), scale * by, at);
        if let Some((scale, offset)) = zoomed {
            self.hold();
            self.set(scale, offset);
        }
    }

    fn drag(
        &self,
        drag: &Drag,
        boxes: &[TargetBox],
        hit: impl Fn([f32; 2], f32) -> Option<Target>,
    ) -> Option<SceneEvent> {
        let (scale, by) = (self.scale.get(), [drag.dx, drag.dy]);
        let at = PLANE.screen_to_world(scale, self.offset.get(), [drag.x, drag.y]);
        let mods = drag.press_mods();
        let mut gesture = self.gesture.borrow_mut();
        match &*gesture {
            _ if drag.phase == Phase::Down => *gesture = Gesture::Pressed(hit(at, REACH / scale)),
            Gesture::Pressed(target) if by[0].hypot(by[1]) > STILL => {
                *gesture = match target {
                    Some(target) if target.drag => Gesture::Drag(target.id.clone()),
                    _ if mods.shift => Gesture::Enclose,
                    _ => Gesture::Pan(self.offset.get()),
                }
            }
            _ => {}
        }
        let up = drag.phase == Phase::Up;
        let now = if up {
            std::mem::take(&mut *gesture)
        } else {
            gesture.clone()
        };
        let (id, action) = match now {
            Gesture::Pressed(target) if up && !drag.cancelled() => {
                let id = target.map(|target| target.id);
                // The first click can change what is under the pointer.
                let same = self.clicked.replace(id.clone()) == id;
                let double = same && drag.clicks == 2;
                if mods.shift || mods.cmd || mods.ctrl {
                    (id, Action::Toggle)
                } else {
                    (id, Action::Click { double })
                }
            }
            Gesture::Enclose if up => {
                self.drawn.set(NOWHERE);
                if drag.cancelled() {
                    return None;
                }
                let from = [0, 1].map(|i| at[i] - by[i] / scale);
                let area = around([at[0], at[1], 0.0, 0.0], [from[0], from[1], 0.0, 0.0]);
                let inside = boxes.iter().filter(|(rect, _)| around(area, *rect) == area);
                let ids = inside.map(|(_, target)| target.id.clone());
                (None, Action::Enclose(ids.collect()))
            }
            Gesture::Enclose => {
                let from = [drag.x - by[0], drag.y - by[1], 0.0, 0.0];
                self.drawn.set(around(from, [drag.x, drag.y, 0.0, 0.0]));
                return None;
            }
            Gesture::Drag(id) => {
                let by = by.map(|by| by / scale);
                let phase = match up {
                    false => DragPhase::Move,
                    true if drag.cancelled() => DragPhase::Cancel,
                    true => DragPhase::End,
                };
                (Some(id), Action::Drag { by, phase })
            }
            Gesture::Pan([left, top]) => {
                self.hold();
                self.offset.set([left + by[0], top + by[1]]);
                return None;
            }
            _ => return None,
        };
        Some(SceneEvent { id, at, action })
    }
}

/// When it appears or `fit` changes, the camera shows every rectangle with an id; when `reveal`
/// does, it moves to have that rectangle in view. `on_hover` is told when the pointer goes over
/// something else, or nothing.
pub fn scene<S: 'static>(
    theme: &Theme,
    camera: &Rc<Camera>,
    layers: Vec<Layer>,
    fit: &str,
    reveal: Option<[f32; 4]>,
    on_hover: Option<fn(&mut S, Option<String>)>,
    on_event: impl Fn(&mut S, SceneEvent, &mut Tx) + 'static,
) -> El {
    let Drawn {
        plane,
        boxes,
        lines,
        written,
    } = draw(camera, layers);

    if !camera.follows {
        camera.follow(boxes.iter().map(|(rect, _)| *rect));
    }
    let fits = if camera.follows {
        !camera.moved.get()
    } else {
        *camera.fitted.borrow() != fit
    };
    if fits {
        camera.fitted.replace(fit.into());
        camera.show_all();
    } else if let Some(rect) = reveal.filter(|_| camera.revealed.get() != reveal) {
        camera.reveal(rect);
    }
    camera.revealed.set(reveal);

    let targets = Rc::new(boxes);
    camera.boxes.replace(targets.clone());
    camera.lines.replace(lines);
    camera.texts.replace(written);
    let hits = camera.clone();
    let hit = Rc::new(move |at: [f32; 2], reach: f32| hits.hit(at, reach));
    let [sized, left, dragged] = [(); 3].map(|()| camera.clone());
    let scene = match on_hover {
        Some(on_hover) => hovers(el(), camera, hit.clone(), on_hover),
        None => el(),
    };
    zooms(scene, camera)
        .w_full()
        .h_full()
        .clip_rounded(0.0)
        .on_layout_any(move |[x, y, w, h], tx| {
            sized.corner.set([x, y]);
            sized.size.set([w, h]);
            sized.fit();
            tx.live_only();
        })
        .on_unmount_any(move |_| {
            left.hovered.take();
            if left.follows {
                return;
            }
            // It can come back as it was, without this function being called.
            left.fitted.take();
            left.fitting.set(Some(left.all.get()));
            left.size.take();
        })
        .on_drag(move |state: &mut S, drag: &mut Drag, tx| {
            match dragged.drag(drag, &targets, &*hit) {
                Some(event) => on_event(state, event, tx),
                None => tx.live_only(),
            }
        })
        .child(
            el().absolute(0.0, 0.0)
                .origin(0.0, 0.0)
                .live_scale(&camera.scale)
                .live_offset(&camera.offset)
                .instant_changes()
                .child(dots(theme.c.border_base))
                .children(plane),
        )
        .child(
            el().absolute(0.0, 0.0)
                .live_rect(&camera.drawn)
                .fill(theme.alpha(theme.c.bg_icon_button_contrast, 0.08))
                .border(1.0, theme.c.bg_icon_button_contrast),
        )
}

/// What the layers become.
struct Drawn {
    plane: Vec<El>,
    boxes: Vec<TargetBox>,
    lines: Vec<TargetLine>,
    written: Vec<([f32; 2], TextStyle)>,
}

fn draw(camera: &Camera, layers: Vec<Layer>) -> Drawn {
    let mut boxes = Vec::new();
    let mut written = Vec::new();
    let mut lines = Vec::new();
    let mut plane = Vec::new();
    // The scene is drawn whole at every change, and its rectangles jump: so must its texts, and the
    // colors, which would fade on whatever takes the place of a shape in the order.
    for (at, layer) in layers.into_iter().enumerate() {
        match layer {
            Layer::Rects {
                rects,
                targets,
                radius,
                color,
                border,
                dashed,
            } => {
                if let Some(color) = color {
                    let (width, edge) = border.unwrap_or((0.0, color));
                    plane.extend(rects.iter().map(|[x, y, w, h]| {
                        let rect = el().absolute(*x, *y).size(*w, *h).radius(radius);
                        // A dash of zero is a solid border.
                        let rect = rect.border_dash(if dashed { 3.0 } else { 0.0 }, 2.0);
                        ([color, edge], rect.fill(color).border(width, edge))
                    }));
                }
                boxes.extend(rects.into_iter().zip(targets.each(at, color)));
            }
            Layer::Curves {
                curves,
                targets,
                width,
                color,
            } => {
                let drawn = |shape: Shape, by| {
                    curves.iter().fold(shape, |shape, points| {
                        shape.stroke_path(&curve(*points, by), width, LineCap::Round, color)
                    })
                };
                plane.extend(
                    together(curves.as_flattened(), drawn).map(|shape| ([color; 2], shape)),
                );
                lines.extend(curves.into_iter().zip(targets.each(at, None)));
            }
            Layer::Arcs { arcs, width, color } => {
                let corners = arcs.iter().flat_map(|[x, y, radius, ..]| {
                    let away = radius + width / 2.0;
                    [x - away, y - away, x + away, y + away]
                });
                let drawn = |shape: Shape, [left, top]: [f32; 2]| {
                    arcs.iter()
                        .fold(shape, |shape, [x, y, radius, start, end]| {
                            let arc = Path::arc([x - left, y - top], *radius, *start, *end);
                            // Round, or its straight pieces would show.
                            shape.stroke_path(&arc, width, LineCap::Round, color)
                        })
                };
                let shape = together(&corners.collect::<Vec<_>>(), drawn);
                plane.extend(shape.map(|shape| ([color; 2], shape)));
            }
            Layer::Triangles { triangles, color } => {
                let drawn = |shape: Shape, [left, top]: [f32; 2]| {
                    let corners = triangles.as_flattened().as_chunks().0.iter();
                    let corners = corners.map(|[x, y]| [x - left, y - top]);
                    shape.triangles(corners.collect::<Vec<_>>(), vec![color; triangles.len()])
                };
                let shape = together(triangles.as_flattened(), drawn);
                plane.extend(shape.map(|shape| ([color; 2], shape)));
            }
            Layer::Texts {
                points,
                texts,
                style,
                width,
                color,
                strikethrough,
                hides,
                edge,
            } => {
                written.extend(points.iter().map(|point| (*point, style)));
                let texts = points.iter().zip(texts).map(|([x, y], content)| {
                    let struck = if strikethrough { content.len() } else { 0 };
                    let text = text(content)
                        .absolute(x - width / 2.0, y - style.line_px() / 2.0)
                        .w(width)
                        .align(Align::Center)
                        .truncate()
                        .font(style)
                        .strike(0, struck, None)
                        .color(color);
                    match edge {
                        Some((edge, anchor)) => text
                            .text_stroke(2.0, edge)
                            .origin(0.5, anchor)
                            .live_scale(&camera.edged),
                        None => text,
                    }
                });
                if hides {
                    let texts = el().absolute(0.0, 0.0).children(texts);
                    plane.push(([color; 2], texts.live_opacity(&camera.small)));
                } else {
                    plane.extend(texts.map(|text| ([color; 2], text)));
                }
            }
        }
    }
    let plane = plane.into_iter().enumerate();
    let plane = plane.map(|(at, (colors, shape))| shape.key(format!("{at} {colors:?}")));
    Drawn {
        plane: plane.collect(),
        boxes,
        lines,
        written,
    }
}

fn zooms(el: El, camera: &Rc<Camera>) -> El {
    let [wheeled, pinched] = [(); 2].map(|()| camera.clone());
    el.on_wheel_any(move |wheel, tx| {
        // As fast as in the previous Nesso; Rune Kit's own is seven times faster.
        wheeled.zoom([wheel.x, wheel.y], (wheel.dy * 0.002).exp2());
        tx.live_only();
        true
    })
    .on_magnify_any(move |pinch, tx| {
        // Also as there, where a browser turns a pinch into a wheel.
        let by = (1.0 + pinch.delta).max(0.01).powf(2.0 * LN_2);
        pinched.zoom([pinch.x, pinch.y], by);
        tx.live_only();
        true
    })
}

/// The key of the field of [`field_over`].
pub const FIELD: &str = "scene-field";

/// To write the text of a rectangle of the scene in its place, in its color and in the style of the
/// text at its center: goes over the scene, as large as it. `shown` is what the field shows, and as
/// that grows, so does the field. None if no rectangle has this id, or the scene isn't on screen.
pub fn field_over(camera: &Rc<Camera>, id: &str, shown: &str, field: TextInput) -> Option<El> {
    let [visible, _] = camera.size.get();
    let boxes = camera.boxes.borrow();
    let found = boxes.iter().filter(|_| visible > 0.0);
    // One without a color is only there to be clicked.
    let ([x, y, w, h], color) = found
        .rev()
        .find_map(|(place, target)| Some((place, target.color.filter(|_| target.id == id)?)))?;
    let [left, top] = [x + w / 2.0, y + h / 2.0];
    // Its caret and its selection must also be seen on that color.
    let mut theme = theme_on(color).clone();
    theme.c.text_base = text_on(color);
    let texts = camera.texts.borrow();
    // Rounded on their own, the two can differ by a little.
    let near = |[x, y]: [f32; 2]| (x - left).abs() < 0.5 && (y - top).abs() < 0.5;
    let style = texts.iter().find(|(point, _)| near(*point));
    let style = style.map_or(theme.ty.ui, |(_, style)| *style);

    let widest = (visible - 2.0 * MARGIN - 1.0) / camera.scale.get().max(1.0);
    let written = rune::text::measure(shown, &[], style, None).0.ceil() + 22.0;
    let width = w.max(written + 4.0).min(widest);
    let place = [left - width / 2.0, top - h / 2.0, width, *h];
    if camera.field.replace(Some(place)) != Some(place) {
        let [width, height] = [width, *h].map(|side| side * camera.legible.get());
        camera.reveal([left - width / 2.0, top - height / 2.0, width, height]);
    }
    let field = field.plain().text_style(style);
    let field = field.width(Some(written.min(width)));
    let field = TextField::textbox_container(row().center())
        .absolute(place[0], place[1])
        .size(width, *h)
        .radius(theme.radius.sm)
        .fill(color)
        .border(1.0, theme.c.bg_icon_button_contrast)
        .live_scale(&camera.legible)
        .key(FIELD)
        .child(field.build(&theme));
    let plane = el()
        .absolute(0.0, 0.0)
        .origin(0.0, 0.0)
        .live_scale(&camera.scale)
        .live_offset(&camera.offset)
        .instant_changes()
        .child(field);
    let closed = camera.clone();
    let over = zooms(el(), camera).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    // The text under it is the same: with both half seen, it would flicker.
    let over = over.transition(Transition::none()).mount_whole();
    let over = over.clip_rounded(0.0).child(plane);
    Some(over.on_unmount_any(move |_| closed.field.set(None)))
}

/// A scene with the zoom and some buttons over it: first one, called `show_all`, for the caller to
/// call [`Camera::show_all`], as it also does with its shortcut, F.
pub fn with_controls<S: 'static>(
    theme: &Theme,
    camera: &Camera,
    show_all: &str,
    on_show_all: fn(&mut S),
    buttons: Vec<El>,
    scene: El,
) -> El {
    let button = icon_button(&icons::MAXIMIZE, show_all).shortcut("F");
    let button = button.on_press(move |state: &mut S, tx: &mut Tx| {
        on_show_all(state);
        tx.live_only();
    });
    let buttons = [button.build(theme)].into_iter().chain(buttons);
    let buttons = buttons.map(|button| {
        let under = el().radius(theme.radius.md).fill(theme.c.bg_base);
        under.child(button)
    });
    let zoom = text(&*camera.zoom.get())
        .font(theme.ty.small)
        .color(theme.c.text_muted)
        .align(Align::End)
        .size(40.0, theme.ty.small.line_px())
        .live_text(&camera.zoom)
        .pin(None, None, Some(16.0), Some(18.0));
    el().w_full()
        .h_full()
        .child(scene)
        .child(
            row()
                .gap(4.0)
                .center_y()
                .pin(Some(12.0), None, None, Some(12.0))
                .children(buttons),
        )
        .child(zoom)
}

/// Reports what is under the pointer only when it changes, so nothing else is drawn again.
fn hovers<S: 'static>(
    scene: El,
    camera: &Rc<Camera>,
    hit: Rc<impl Fn([f32; 2], f32) -> Option<Target> + 'static>,
    on_hover: fn(&mut S, Option<String>),
) -> El {
    let [over, left] = [(); 2].map(|()| camera.clone());
    scene
        .on_pointer_move_local(move |state: &mut S, pointer, tx| {
            let scale = over.scale.get();
            let at = PLANE.screen_to_world(scale, over.offset.get(), [pointer.x, pointer.y]);
            let id = hit(at, REACH / scale).map(|target| target.id);
            // What is being dragged can be a little behind the pointer.
            let busy = !matches!(*over.gesture.borrow(), Gesture::None);
            if busy || *over.hovered.borrow() == id {
                tx.live_only();
            } else {
                over.hovered.replace(id.clone());
                on_hover(state, id);
            }
        })
        .on_hover_change(move |state: &mut S, inside, tx| {
            if inside || left.hovered.take().is_none() {
                tx.live_only();
            } else {
                on_hover(state, None);
            }
        })
}

impl Targets {
    fn each(self, layer: usize, color: Option<Color>) -> impl Iterator<Item = Target> {
        let drag = self.drag;
        self.ids.into_iter().map(move |id| Target {
            id,
            drag,
            layer,
            color,
        })
    }
}

/// Shapes of one style as a single element, which costs much less than one each. They are drawn
/// from its top left corner; none if there are no points.
fn together(points: &[f32], draw: impl FnOnce(Shape, [f32; 2]) -> Shape) -> Option<El> {
    let points = points.as_chunks().0.iter().map(|[x, y]| [*x, *y, 0.0, 0.0]);
    let [x, y, w, h] = points.reduce(around)?;
    let shape = draw(Shape::new(), [x, y]);
    // A straight line also has a size, or it would not be drawn.
    Some(canvas(shape).absolute(x, y).size(w.max(1.0), h.max(1.0)))
}

/// The point of a curve at `t`, from 0 to 1.
fn along([x1, y1, x2, y2, x3, y3, x4, y4]: &[f32; 8], t: f32) -> [f32; 2] {
    let u = 1.0 - t;
    let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    [[x1, x2, x3, x4], [y1, y2, y3, y4]].map(|on| {
        on.into_iter()
            .zip(weights)
            .map(|(at, weight)| at * weight)
            .sum()
    })
}

fn curve(points: [f32; 8], [left, top]: [f32; 2]) -> Path {
    let [x1, y1, x2, y2, x3, y3, x4, y4] = points;
    let at = |x, y| [x - left, y - top];
    Path::new()
        .move_to(at(x1, y1))
        .cubic_to(at(x2, y2), at(x3, y3), at(x4, y4))
}

/// The smallest rectangle with both.
fn around([x, y, w, h]: [f32; 4], [x2, y2, w2, h2]: [f32; 4]) -> [f32; 4] {
    let (left, top) = (x.min(x2), y.min(y2));
    [
        left,
        top,
        (x + w).max(x2 + w2) - left,
        (y + h).max(y2 + h2) - top,
    ]
}

fn dots(color: Color) -> El {
    thread_local! {
        static DOT: Pixels = {
            let side = GAP * SHARP;
            let center = side as f32 / 2.0;
            let alpha = |i: u32| {
                let [x, y] = [i % side, i / side].map(|i| i as f32 + 0.5 - center);
                // Its radius is 0.75 points, with a soft edge.
                let inside = 0.75 * SHARP as f32 + 0.5 - x.hypot(y);
                (inside.clamp(0.0, 1.0) * 255.0) as u8
            };
            let pixels = (0..side * side).flat_map(|i| [255, 255, 255, alpha(i)]);
            Pixels::from_rgba(side, side, pixels.collect())
        };
    }
    el().absolute(-FAR, -FAR)
        .size(2.0 * FAR, 2.0 * FAR)
        .pixels_tile(&DOT.with(Pixels::clone), [GAP as f32; 2])
        .pixels_tint(color)
}
