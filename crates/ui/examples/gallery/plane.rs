//! A scene with boxes that can be moved.

use super::Gallery;
use nesso_ui::Theme;
use nesso_ui::components::scene::{Action, Camera, DragPhase, Layer, SceneEvent, scene};
use rune::{El, el};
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
        let rects = |by: f32, color, ids| Layer::Rects {
            rects: vec![[x - by, y - by, w + 2.0 * by, h + 2.0 * by]],
            ids,
            radius: 8.0 + by,
            color,
        };
        let text = Layer::Texts {
            points: vec![[x + w / 2.0, y + h / 2.0]],
            texts: vec![name.to_string()],
            style: theme.ty.ui,
            width: w - 24.0,
            color: theme.c.text_base,
        };
        let id = vec![name.to_string()];
        [
            rects(1.0, border, vec![]),
            rects(0.0, theme.c.bg_base, id),
            text,
        ]
    });
    let on_event = |g: &mut Gallery, event, _: &mut _| g.plane.on_event(event);
    let scene = scene(
        theme,
        &g.plane.camera,
        layers.collect(),
        "boxes",
        None,
        on_event,
    );
    el().w_full().h_full().child(scene)
}
