pub(crate) mod layout;

use crate::core::Graph;
use layout::{Bubble, Simulation};
use rune::{Align, Color, Drag, El, LineCap, Phase, Shape, TextStyle, Tx, canvas, el, hex, text};
use rune_headless::{WheelMode, ZoomPan, ZoomPanGeom, ZoomPanView};
use std::{cell::Cell, time::Duration};

#[derive(Clone, Copy, Default)]
struct Bounds {
    origin: [f32; 2],
    extent: [f32; 2],
}

impl Bounds {
    fn of(bubbles: &[Bubble]) -> Self {
        let [mut left, mut top, mut right, mut bottom] = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for bubble in bubbles {
            let (x, y, radius) = (bubble.x as f32, bubble.y as f32, bubble.radius as f32);
            let half = radius + 120.0;
            left = left.min(x - half);
            right = right.max(x + half);
            top = top.min(y - radius);
            bottom = bottom.max(y + radius + 26.0);
        }
        Self {
            origin: [left, top],
            extent: [right - left, bottom - top],
        }
    }
}

struct ConceptDrag {
    index: usize,
    offset: [f64; 2],
    before: Vec<Bubble>,
}

#[derive(Default)]
pub struct Overview {
    graph: Graph,
    simulation: Simulation,
    last_tick: Option<u64>,
    fit_bounds: Cell<Bounds>,
    pointer: Option<[f32; 2]>,
    hovered: Option<usize>,
    dragged: Option<ConceptDrag>,
    pub camera: ZoomPan,
}

impl Overview {
    pub fn new(graph: Graph) -> Self {
        Self {
            simulation: Simulation::settled(&graph),
            graph,
            camera: ZoomPan::new().with_wheel_mode(WheelMode::Zoom),
            ..Self::default()
        }
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// For edits that leave the layout alone, such as map positions.
    pub fn graph_mut(&mut self) -> &mut Graph {
        &mut self.graph
    }

    fn world(&self, at: [f32; 2]) -> [f64; 2] {
        let [x, y] = self.camera.screen_to_world(at);
        let [left, top] = self.fit_bounds.get().origin;
        [
            f64::from(x) + f64::from(left),
            f64::from(y) + f64::from(top),
        ]
    }

    fn hit(&self, [x, y]: [f64; 2]) -> Option<usize> {
        self.simulation.bubbles.iter().rposition(|bubble| {
            (bubble.x - x).powi(2) + (bubble.y - y).powi(2) <= bubble.radius.powi(2)
        })
    }

    pub fn hover(&mut self, at: Option<[f32; 2]>) -> bool {
        self.pointer = at;
        let hit = self
            .dragged
            .as_ref()
            .map(|grab| grab.index)
            .or_else(|| at.and_then(|at| self.hit(self.world(at))));
        std::mem::replace(&mut self.hovered, hit) != hit
    }

    /// Pans, or moves the concept under the pointer; returns it when it was only clicked.
    pub fn drag(&mut self, drag: &Drag, tx: &mut Tx) -> Option<usize> {
        let at = [drag.x, drag.y];
        let pointer = self.world(at);
        if drag.phase == Phase::Down {
            self.hovered = self.hit(pointer);
            self.dragged = self.hovered.map(|index| {
                let bubble = &self.simulation.bubbles[index];
                ConceptDrag {
                    index,
                    offset: [bubble.x - pointer[0], bubble.y - pointer[1]],
                    before: self.simulation.bubbles.clone(),
                }
            });
        }
        let Some(grab) = &self.dragged else {
            self.camera.handle_drag(drag, tx);
            return None;
        };
        let clicked = clicked(drag).then_some(grab.index);
        if !drag.cancelled() {
            // Hold the current projection while the graph's drawing bounds change.
            if self.camera.fitted() {
                let (scale, pan) = self.camera.resolved();
                self.camera.set_view(ZoomPanView::Held { scale, pan }, tx);
            }
            let position = std::array::from_fn(|axis| pointer[axis] + grab.offset[axis]);
            self.simulation.pin(grab.index, position);
        }
        if drag.phase == Phase::Up
            && let Some(grab) = self.dragged.take()
        {
            if drag.cancelled() {
                self.simulation.cancel(grab.before);
                tx.instant();
            } else {
                self.simulation.release();
            }
            let [w, h] = self.camera.geom().viewport;
            let inside = (0.0..w).contains(&at[0]) && (0.0..h).contains(&at[1]);
            self.hover((inside && !drag.cancelled()).then_some(at));
        }
        if drag.phase == Phase::Down {
            tx.wake_after(Duration::ZERO);
        }
        clicked
    }

    pub fn tick(&mut self, tx: &mut Tx) -> bool {
        // Rune may poll again after dispatching input in the same frame.
        let frame = Some(tx.frame_id());
        if !self.simulation.active() || self.last_tick == frame {
            return false;
        }
        self.last_tick = frame;
        self.simulation.tick();
        self.hover(self.pointer);
        if self.simulation.active() {
            tx.wake_after(Duration::ZERO);
        }
        true
    }

    pub fn draw(&self, viewport: [f32; 2], dark: bool) -> El {
        // Nesso's Kernel theme, with the mixed node border from draw.ts.
        let [bg, foreground, muted, edge, border, surface, primary, halo] = if dark {
            [
                "#17181b",
                "#e3e5e8",
                "#9a9fa7",
                "#5d6169",
                "#54575d",
                "#1c1d20",
                "#e6e8ec",
                "#e6e8ec2e",
            ]
        } else {
            [
                "#fafafb",
                "#2f3237",
                "#62666d",
                "#a9aeb6",
                "#b4b8bf",
                "#ffffff",
                "#1a202b",
                "#1a202b24",
            ]
        }
        .map(|color| hex(color).unwrap());
        let pane = el().w_full().h_full().fill(bg).clip_rounded(0.0);
        let bubbles = &self.simulation.bubbles;
        if bubbles.is_empty() {
            return pane;
        }
        let bounds = Bounds::of(bubbles);
        if self.camera.fitted() {
            self.fit_bounds.set(bounds);
        }
        let frame = self.fit_bounds.get();
        let (scale, [left, top]) = self.camera.measure(ZoomPanGeom {
            content: frame.extent,
            padding: 36.0,
            min_scale: 0.001,
            ..ZoomPanGeom::unbounded(viewport)
        });
        let label_scale = scale.min(1.0);
        let point = |bubble: &Bubble| {
            [
                (bubble.x as f32 - bounds.origin[0]) * scale,
                (bubble.y as f32 - bounds.origin[1]) * scale,
            ]
        };
        let mut near = vec![self.hovered.is_none(); bubbles.len()];
        let mut shape = Shape::new();
        let mut labels = Vec::new();
        let mut relation_labels = Vec::new();
        for relation in &self.graph.relations {
            let (source, target) = (relation.source, relation.target);
            if source == target {
                continue;
            }
            let active = self.hovered == Some(source) || self.hovered == Some(target);
            let from = point(&bubbles[source]);
            let to = point(&bubbles[target]);
            let angle = (to[1] - from[1]).atan2(to[0] - from[0]);
            let clearance = bubbles[target].radius as f32 * scale + 1.5;
            let end = [
                to[0] - angle.cos() * clearance,
                to[1] - angle.sin() * clearance,
            ];
            let opacity = if self.hovered.is_none() || active {
                1.0
            } else {
                0.4
            };
            let color = if active { foreground } else { edge };
            shape = shape.line(
                from,
                end,
                if active { 1.25 } else { 0.75 },
                LineCap::Round,
                color.alpha(opacity),
            );
            let wing = |side: f32| {
                let angle = angle + side * 0.45;
                [
                    end[0] - angle.cos() * 6.0 * label_scale,
                    end[1] - angle.sin() * 6.0 * label_scale,
                ]
            };
            shape = shape.fill(
                [end, wing(-1.0), wing(1.0)],
                if active { foreground } else { muted }.alpha(opacity),
            );
            if active {
                near[source] = true;
                near[target] = true;
                let label = &self.graph.types[relation.kind].label;
                if !label.is_empty() {
                    let [x, y] = [(from[0] + to[0]) * 0.5, (from[1] + to[1]) * 0.5];
                    relation_labels.push(graph_label(
                        label,
                        [x, y - 6.0 * label_scale],
                        TextStyle::new(11.0 * label_scale, 400.0),
                        muted,
                        bg,
                    ));
                }
            }
        }
        for (i, bubble) in bubbles.iter().enumerate() {
            let [x, y] = point(bubble);
            let radius = bubble.radius as f32 * scale;
            let opacity = if near[i] || self.hovered == Some(i) {
                1.0
            } else {
                0.4
            };
            let circle = |shape: Shape, r: f32, color| {
                shape.rounded_rect([x - r, y - r, 2.0 * r, 2.0 * r], r, color)
            };
            shape = circle(shape, radius + 0.75, bg);
            let selected = self.hovered == Some(i);
            if selected {
                shape = circle(shape, radius + 5.0 * scale, halo);
                shape = circle(shape, radius + 0.75, primary);
            } else {
                shape = circle(shape, radius + 0.5, bg.mix(border, opacity));
                shape = circle(shape, (radius - 0.5).max(0.0), bg.mix(surface, opacity));
            }

            if scale >= 0.45 || selected || (self.hovered.is_some() && near[i]) {
                let label = &self.graph.concepts[i].label;
                let shown = match label.char_indices().nth(32) {
                    Some(_) => format!("{}…", label.chars().take(31).collect::<String>()),
                    None => label.clone(),
                };
                labels.push(graph_label(
                    &shown,
                    [x, y + radius + 4.0 * label_scale],
                    TextStyle::new(12.0 * label_scale, if selected { 600.0 } else { 400.0 }),
                    foreground.alpha(opacity),
                    bg.alpha(opacity),
                ));
            }
        }

        pane.child(
            el().absolute(
                left + (bounds.origin[0] - frame.origin[0]) * scale,
                top + (bounds.origin[1] - frame.origin[1]) * scale,
            )
            .size(bounds.extent[0] * scale, bounds.extent[1] * scale)
            .live_offset(self.camera.pan_live_binding())
            .child(canvas(shape).absolute(0.0, 0.0).w_full().h_full())
            .children(labels)
            .children(relation_labels),
        )
    }
}

/// Whether a drag ended as a plain click.
pub fn clicked(drag: &Drag) -> bool {
    drag.phase == Phase::Up
        && !drag.cancelled()
        && (drag.x - drag.start_x).hypot(drag.y - drag.start_y) < 3.0
}

fn graph_label(label: &str, [x, y]: [f32; 2], font: TextStyle, color: Color, bg: Color) -> El {
    let half = 120.0 * font.size / 12.0;
    text(label)
        .absolute(x - half, y)
        .w(2.0 * half)
        .align(Align::Center)
        .truncate()
        .font(font)
        .color(color)
        .text_stroke(2.0 * font.size / 12.0, bg)
}
