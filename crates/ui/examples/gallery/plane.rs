//! A scene with boxes that can be moved, an arrow that can only be clicked, and arcs. Several can be
//! selected, with Shift.

use super::Gallery;
use nesso_ui::components::scene::{
    Action, Camera, DragPhase, Layer, SceneEvent, Targets, scene, with_controls,
};
use nesso_ui::{Theme, outline_color};
use rune::El;
use std::{f32::consts::FRAC_PI_2, rc::Rc};

pub struct Plane {
    camera: Rc<Camera>,
    pub boxes: Vec<(&'static str, [f32; 2])>,
    /// Where the one being moved started from.
    from: Option<[f32; 2]>,
    pub selected: Vec<String>,
}

const SIZE: [f32; 2] = [140.0, 44.0];

impl Plane {
    pub fn new() -> Self {
        Self {
            camera: Rc::default(),
            boxes: vec![
                ("Memory", [0.0, 0.0]),
                ("Sleep", [220.0, 90.0]),
                ("A name too long for its box", [60.0, 120.0]),
                ("Under and over", [100.0, 150.0]),
            ],
            from: None,
            selected: vec!["Sleep".into()],
        }
    }

    fn on_event(&mut self, event: SceneEvent) {
        let (by, phase) = match event.action {
            Action::Drag { by, phase } => (by, phase),
            Action::Click { .. } => return self.selected = event.id.into_iter().collect(),
            Action::Toggle => {
                let before = self.selected.len();
                self.selected.retain(|id| Some(id) != event.id.as_ref());
                if self.selected.len() == before {
                    self.selected.extend(event.id);
                }
                return;
            }
            Action::Enclose(ids) => return self.selected = ids,
        };
        let mut boxes = self.boxes.iter_mut();
        let moved = boxes.find(|(name, _)| event.id.as_deref() == Some(name));
        let (_, at) = moved.expect("only what has an id is dragged");
        let from = *self.from.get_or_insert(*at);
        *at = [from[0] + by[0], from[1] + by[1]];
        if !matches!(phase, DragPhase::Move) {
            self.from = None;
        }
    }
}

pub fn view(g: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let [w, h] = SIZE;
    let layers = g.plane.boxes.iter().flat_map(|(name, [x, y])| {
        let selected = g.plane.selected.iter().any(|id| id == name);
        let border = if selected {
            theme.c.text_base
        } else {
            theme.c.border_base
        };
        let rects = Layer::Rects {
            rects: vec![[*x, *y, w, h]],
            targets: Targets {
                ids: vec![name.to_string()],
                drag: true,
            },
            radius: 8.0,
            color: Some(theme.c.bg_base),
            border: Some((1.0, border)),
            dashed: false,
        };
        let text = Layer::Texts {
            points: vec![[x + w / 2.0, y + h / 2.0]],
            texts: vec![name.to_string()],
            style: theme.ty.ui,
            width: w - 24.0,
            color: theme.c.text_base,
            strikethrough: false,
            hides: false,
            edge: None,
        };
        [rects, text]
    });
    let color = if g.plane.selected.iter().any(|id| id == "Arrow") {
        theme.c.text_base
    } else {
        theme.c.border_active
    };
    let arrow = [
        Layer::Curves {
            curves: vec![[140.0, 22.0, 215.0, 22.0, 290.0, 22.0, 290.0, 90.0]],
            targets: Targets {
                ids: vec!["Arrow".into()],
                drag: false,
            },
            width: 1.5,
            color,
        },
        Layer::Triangles {
            triangles: vec![[290.0, 90.0, 286.0, 82.0, 294.0, 82.0]],
            color,
        },
        Layer::Rects {
            rects: vec![[382.0, 4.0, 36.0, 36.0]],
            targets: Targets::default(),
            radius: 18.0,
            color: Some(theme.c.bg_base),
            border: Some((1.0, color)),
            dashed: true,
        },
        Layer::Arcs {
            arcs: vec![[400.0, 22.0, 24.0, -FRAC_PI_2, FRAC_PI_2]],
            width: 6.0,
            color: outline_color(0),
        },
    ];
    let on_event = |g: &mut Gallery, event, _: &mut _| g.plane.on_event(event);
    let scene = scene(
        theme,
        &g.plane.camera,
        arrow.into_iter().chain(layers).collect(),
        "boxes",
        None,
        None,
        on_event,
    );
    let show_all = |g: &mut Gallery| g.plane.camera.show_all();
    let camera = &g.plane.camera;
    with_controls(
        theme,
        camera,
        "Show everything",
        show_all,
        Vec::new(),
        scene,
    )
}
