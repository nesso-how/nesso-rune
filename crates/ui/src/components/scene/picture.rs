//! A scene as an image: whole, at its own size, and without what is there only for the person at the
//! window, such as the background dots.

use super::{Camera, Layer, MARGIN, around, draw};
use crate::{FAMILIES, FONTS, Theme};
use rune::text::{TextSystem, measure};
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

    /// Not if it is so stretched that a side would be less than a pixel.
    pub fn fits(&self) -> bool {
        let mut sides = self.size().into_iter();
        sides.all(|side| side > 0.0 && side * self.scale() >= 1.0)
    }

    fn size(&self) -> [f32; 2] {
        let [_, _, width, height] = self.bounds;
        [width, height].map(|side| side + 2.0 * MARGIN)
    }

    /// Less sharp if it would be too large otherwise.
    fn scale(&self) -> f32 {
        let [width, height] = self.size();
        SHARP
            .min(LONGEST / width.max(height))
            .min((MOST / (width * height)).sqrt())
    }

    pub fn to_png(self) -> Result<Vec<u8>, String> {
        self.pixels()?.to_png().map_err(|error| error.to_string())
    }

    fn pixels(self) -> Result<Pixels, String> {
        let env = Env::new(self.theme.dark, self.scale());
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
    let ([x, y, ..], [width, height]) = (picture.bounds, picture.size());
    let plane = draw(&Camera::default(), picture.layers).plane;
    let sheet = el()
        .key(KEY)
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(picture.theme.c.bg_base)
        .child(el().absolute(MARGIN - x, MARGIN - y).children(plane));
    el().child(sheet)
}

/// The rectangles that hold what a layer draws.
fn bounds(layer: &Layer) -> Vec<[f32; 4]> {
    // Each with a line of this width around it.
    let points = |points: &[f32], width: f32| {
        let points = points.as_chunks().0.iter();
        let around = |[x, y]: &[f32; 2]| [x - width / 2.0, y - width / 2.0, width, width];
        points.map(around).collect()
    };
    match layer {
        // Those without a color are only there to be clicked.
        Layer::Rects { color: None, .. } => Vec::new(),
        Layer::Rects { rects, .. } => rects.clone(),
        Layer::Curves { curves, width, .. } => points(curves.as_flattened(), *width),
        Layer::Triangles { triangles, .. } => points(triangles.as_flattened(), 0.0),
        Layer::Arcs { arcs, width, .. } => {
            let around = |[x, y, r, ..]: &[f32; 5]| points(&[*x, *y], 2.0 * r + width);
            arcs.iter().flat_map(around).collect()
        }
        Layer::Texts {
            points,
            texts,
            style,
            width,
            ..
        } => {
            let texts = points.iter().zip(texts).map(|([x, y], content)| {
                // It is drawn on one line, whatever it has.
                let content = content.replace('\n', " ");
                let (w, h) = (measure(&content, &[], *style, None).0, style.line_px());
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
    use rune::{Color, TextStyle, text::with_fonts};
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

    const STYLE: TextStyle = TextStyle::new(13.0, 400.0);

    fn written(text: &str, width: f32) -> Layer {
        Layer::Texts {
            points: vec![[0.0, 0.0]],
            texts: vec![text.into()],
            style: STYLE,
            width,
            color: RED,
            strikethrough: false,
            hides: true,
            edge: None,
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
    fn what_each_layer_draws_is_inside() {
        let (targets, color) = (Targets::default, RED);
        let line = STYLE.line_px();
        for (layer, expected) in [
            (
                rects(vec![[10.0, 20.0, 30.0, 40.0]], Some(RED)),
                [10.0, 20.0, 30.0, 40.0],
            ),
            (
                Layer::Curves {
                    curves: vec![[0.0, 0.0, 0.0, 30.0, 40.0, 30.0, 40.0, 0.0]],
                    targets: targets(),
                    width: 100.0,
                    color,
                },
                [-50.0, -50.0, 140.0, 130.0],
            ),
            (
                Layer::Arcs {
                    arcs: vec![[5.0, 0.0, 20.0, 0.0, 1.0]],
                    width: 100.0,
                    color,
                },
                [-65.0, -70.0, 140.0, 140.0],
            ),
            (
                Layer::Triangles {
                    triangles: vec![[0.0, 0.0, 10.0, 0.0, 5.0, 8.0]],
                    color,
                },
                [0.0, 0.0, 10.0, 8.0],
            ),
            (
                written("Photosynthesis", 30.0),
                [-15.0, -line / 2.0, 30.0, line],
            ),
        ] {
            let _fonts = with_fonts(FONTS, FAMILIES);
            let picture = Picture::new(theme(false), vec![layer]).expect("there is something");
            let bounds = picture.bounds;
            let near = bounds
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1.0);
            assert!(near, "{bounds:?} {expected:?}");
        }
    }

    #[test]
    fn one_too_stretched_does_not_fit() {
        for (size, fits) in [
            ([60_000.0, 900.0], true),
            ([3e6, 20.0], false),
            ([20.0, -500.0], false),
            ([-500.0, -500.0], false),
            ([f32::INFINITY, 20.0], false),
        ] {
            let rect = rects(vec![[0.0, 0.0, size[0], size[1]]], Some(RED));
            let picture = Picture::new(theme(false), vec![rect]).expect("there is something");
            assert_eq!(picture.fits(), fits, "{size:?}");
        }
    }

    #[test]
    fn a_text_is_not_cut() {
        let ([width, height], at) = drawn(vec![written("One\nTwo\nThree\nFour", 240.0)]);
        let [right, bottom] = [width, height].map(|side| side / SHARP / 2.0);
        let has_ink = |x: f32| {
            let mut column = (0..100).map(|i| (i as f32 / 50.0 - 1.0) * (bottom - 1.0));
            column.any(|y| at(x, y).g < 0.5)
        };
        let mut columns = (0..200).map(|i| (i as f32 / 100.0 - 1.0) * (right - 1.0));
        let edges = [
            columns.clone().find(|x| has_ink(*x)),
            columns.rfind(|x| has_ink(*x)),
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
