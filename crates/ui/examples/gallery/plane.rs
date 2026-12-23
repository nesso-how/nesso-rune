//! A scene with boxes that can be moved, and an arrow that can only be clicked.

use super::Gallery;
use nesso_ui::Theme;
use nesso_ui::components::scene::{
    Action, Camera, DragPhase, Layer, SceneEvent, Targets, scene, with_controls,
};
use rune::El;
use std::rc::Rc;

pub struct Plane {
    camera: Rc<Camera>,
    pub boxes: Vec<(&'static str, [f32; 2])>,
    /// Where the one being moved started from.
    from: Option<[f32; 2]>,
    pub selected: Option<String>,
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
            selected: Some("Sleep".into()),
        }
    }

    fn on_event(&mut self, event: SceneEvent) {
        let Action::Drag { by, phase } = event.action else {
            self.selected = event.id;
            return;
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
        let selected = g.plane.selected.as_deref() == Some(name);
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
        };
        let text = Layer::Texts {
            points: vec![[x + w / 2.0, y + h / 2.0]],
            texts: vec![name.to_string()],
            style: theme.ty.ui,
            width: w - 24.0,
            color: theme.c.text_base,
            hides: false,
            edge: None,
        };
        [rects, text]
    });
    let color = if g.plane.selected.as_deref() == Some("Arrow") {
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
    with_controls::<Gallery>(theme, &g.plane.camera, "Show everything", scene)
}
