//! A scene as an image: whole, at its own size, and without what is there only for the person at the
//! window, such as the background dots.

use super::{Camera, Layer, MARGIN, around, draw};
use crate::{FAMILIES, FONTS, Theme};
use rune::text::{TextSystem, measure, with_fonts};
use rune::{Cx, El, Env, Pixels, Runtime, el};
use std::cell::RefCell;

/// It can go to another thread, where drawing it doesn't stop the window.
pub struct Picture {
    theme: &'static Theme,
    layers: Vec<Layer>,
    /// The part of the plane with something in it.
    bounds: [f32; 4],
}

/// Pixels per point.
const SHARP: f32 = 2.0;
/// Rune's limits: the pixels of a side, and all of them, with room for a rounding.
const LONGEST: f32 = 16_384.0;
const MOST: f32 = 66e6;
const KEY: &str = "picture";

impl Picture {
    /// None if there is nothing in these layers.
    pub fn new(theme: &'static Theme, layers: Vec<Layer>) -> Option<Self> {
        let bounds = layers.iter().flat_map(bounds).reduce(around)?;
        Some(Self {
            theme,
            layers,
            bounds,
        })
    }

    /// Less sharp if it would be too large otherwise.
    pub fn to_png(self) -> Result<Vec<u8>, String> {
        self.pixels()?.to_png().map_err(|error| error.to_string())
    }

    fn pixels(self) -> Result<Pixels, String> {
        // Each thread has its own.
        let _fonts = with_fonts(FONTS, FAMILIES);
        let [_, _, width, height] = self.bounds.map(|side| side + 2.0 * MARGIN);
        let scale = SHARP
            .min(LONGEST / width.max(height))
            .min((MOST / (width * height)).sqrt());
        let env = Env::new(self.theme.dark, scale);
        let text = TextSystem::new(FONTS, FAMILIES);
        let state = RefCell::new(Some(self));
        let mut runtime = Runtime::with_text(state, view, (1.0, 1.0), env, text);
        runtime.frame(0.0);
        runtime.capture_subtree_pixels(KEY)
    }
}

/// Only for the first frame, as there is no other.
fn view(state: &RefCell<Option<Picture>>, _: &mut Cx<RefCell<Option<Picture>>>) -> El {
    let Some(picture) = state.take() else {
        return el();
    };
    let [x, y, width, height] = picture.bounds;
    let plane = draw(&Camera::default(), picture.layers).plane;
    let sheet = el()
        .key(KEY)
        .absolute(0.0, 0.0)
        .size(width + 2.0 * MARGIN, height + 2.0 * MARGIN)
        .fill(picture.theme.c.bg_base)
        .child(el().absolute(MARGIN - x, MARGIN - y).children(plane));
    el().child(sheet)
}

/// The rectangles that hold what a layer draws, but for the width of its lines.
fn bounds(layer: &Layer) -> Vec<[f32; 4]> {
    let points = |points: &[f32]| {
        let points = points.as_chunks().0.iter();
        points.map(|[x, y]| [*x, *y, 0.0, 0.0]).collect()
    };
    match layer {
        // Those without a color are only there to be clicked.
        Layer::Rects { color: None, .. } => Vec::new(),
        Layer::Rects { rects, .. } => rects.clone(),
        Layer::Curves { curves, .. } => points(curves.as_flattened()),
        Layer::Triangles { triangles, .. } => points(triangles.as_flattened()),
        Layer::Arcs { arcs, .. } => {
            let around = |[x, y, r, ..]: &[f32; 5]| [x - r, y - r, 2.0 * r, 2.0 * r];
            arcs.iter().map(around).collect()
        }
        Layer::Texts {
            points,
            texts,
            style,
            width,
            ..
        } => {
            let texts = points.iter().zip(texts).map(|([x, y], content)| {
                let (w, h) = (measure(content, &[], *style, None).0, style.line_px());
                let w = w.min(*width);
                [x - w / 2.0, y - h / 2.0, w, h]
            });
            texts.collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{components::scene::Targets, theme};
    use rune::{Color, TextStyle};
    use std::thread;

    const RED: Color = Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };

    fn rects(rects: Vec<[f32; 4]>, color: Option<Color>) -> Layer {
        Layer::Rects {
            rects,
            targets: Targets::default(),
            radius: 0.0,
            color,
            border: None,
            dashed: false,
        }
    }

    /// Its size, and the color of the pixel at this point of the plane.
    fn drawn(layers: Vec<Layer>) -> ([f32; 2], impl Fn(f32, f32) -> Color) {
        // As in the window.
        let _fonts = with_fonts(FONTS, FAMILIES);
        let picture = Picture::new(theme(false), layers).expect("there is something");
        let [x, y, width, _] = picture.bounds;
        let pixels = thread::spawn(|| picture.pixels()).join();
        let pixels = pixels.expect("it draws").expect("it fits");
        let (w, h, rgba) = pixels.to_rgba().expect("it has pixels");
        let scale = w as f32 / (width + 2.0 * MARGIN);
        let at = move |px: f32, py: f32| {
            let [left, top] = [px - x, py - y].map(|it| ((it + MARGIN) * scale) as usize);
            let [r, g, b, a] =
                rgba.as_chunks().0[top * w as usize + left].map(|it| it as f32 / 255.0);
            Color { r, g, b, a }
        };
        ([w, h].map(|side| side as f32), at)
    }

    #[test]
    fn it_has_everything_wherever_it_is_and_nothing_else() {
        let far = [[-3000.0, -500.0, 20.0, 20.0], [1000.0, 700.0, 20.0, 20.0]];
        let (size, at) = drawn(vec![rects(far.to_vec(), Some(RED))]);
        assert_eq!(size, [4100.0, 1300.0].map(|side| side * SHARP));
        for [x, y, ..] in far {
            assert_eq!(at(x + 10.0, y + 10.0), RED);
        }
        let background = theme(false).c.bg_base.hex();
        // Where the window has the dots too.
        for (i, j) in (0..200).flat_map(|i| (0..60).map(move |j| (i, j))) {
            let [x, y] = [-2960.0 + i as f32 * 20.0, -520.0 + j as f32 * 20.0];
            assert_eq!(at(x, y).hex(), background, "{x} {y}");
        }
    }

    #[test]
    fn a_text_is_not_cut() {
        let text = Layer::Texts {
            points: vec![[0.0, 0.0]],
            texts: vec!["Photosynthesis".into()],
            style: TextStyle::new(13.0, 400.0),
            width: 240.0,
            color: RED,
            strikethrough: false,
            hides: true,
            edge: None,
        };
        let ([width, height], at) = drawn(vec![text]);
        let [right, bottom] = [width, height].map(|side| side / SHARP / 2.0);
        let written = |x: f32| {
            let mut column = (0..100).map(|i| (i as f32 / 50.0 - 1.0) * (bottom - 1.0));
            column.any(|y| at(x, y).g < 0.5)
        };
        let mut columns = (0..200).map(|i| (i as f32 / 100.0 - 1.0) * (right - 1.0));
        let edges = [
            columns.clone().find(|x| written(*x)),
            columns.rfind(|x| written(*x)),
        ];
        let edges = edges.map(|x| x.expect("it is written").abs());
        let edge = right - MARGIN;
        assert!(
            edges.iter().all(|x| (x - edge).abs() < 3.0),
            "{edges:?} {edge}"
        );
    }

    #[test]
    fn one_too_large_is_less_sharp() {
        for far in [[9000.0, 9000.0], [60000.0, 900.0]] {
            let far = [far[0], far[1], 20.0, 20.0];
            let all = vec![[0.0, 0.0, 20.0, 20.0], far];
            let ([width, height], at) = drawn(vec![rects(all, Some(RED))]);
            let sharp = width / (far[0] + 100.0);
            assert!(sharp < SHARP, "{width} {height}");
            assert_eq!([at(10.0, 10.0), at(far[0] + 10.0, far[1] + 10.0)], [RED; 2]);
        }
    }

    #[test]
    fn there_is_none_of_nothing() {
        let hidden = rects(vec![[0.0, 0.0, 20.0, 20.0]], None);
        for layers in [vec![], vec![rects(vec![], Some(RED)), hidden]] {
            assert!(Picture::new(theme(false), layers).is_none());
        }
    }
}
