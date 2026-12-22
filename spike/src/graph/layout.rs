// Adapted from d3-force 3.0.0 and d3-quadtree 3.0.1.
// Copyright 2010-2021 Mike Bostock
//
// Permission to use, copy, modify, and/or distribute this software for any purpose
// with or without fee is hereby granted, provided that the above copyright notice
// and this permission notice appear in all copies.
//
// THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH
// REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND
// FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
// INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS
// OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER
// TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
// THIS SOFTWARE.

use crate::core::Graph;

const SPACING: f64 = 96.0;
const NONE: usize = usize::MAX;
const ALPHA_MIN: f64 = 0.001;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Bubble {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

#[derive(Default)]
pub(crate) struct Simulation {
    pub bubbles: Vec<Bubble>,
    links: Vec<(usize, usize, f64, f64, f64)>,
    radii: Vec<f64>,
    velocity: Vec<[f64; 2]>,
    points: Vec<[f64; 2]>,
    tree: Vec<Quad>,
    next: Vec<usize>,
    seed: u32,
    alpha: f64,
    alpha_target: f64,
    decay: f64,
    pinned: Option<usize>,
}

impl Simulation {
    pub fn settled(graph: &Graph) -> Self {
        let edges: Vec<_> = graph
            .relations
            .iter()
            .map(|edge| (edge.source, edge.target))
            .collect();
        let mut simulation = Self::new(graph.concepts.iter().map(|c| c.id.as_str()), &edges);
        simulation.settle();
        simulation
    }

    /// A fresh simulation at full heat. Ids seed the starting positions, so a graph lays out the
    /// same way every time; self-loops are ignored.
    pub fn new<'a>(ids: impl ExactSizeIterator<Item = &'a str>, edges: &[(usize, usize)]) -> Self {
        let count = ids.len();
        if count == 0 {
            return Self::default();
        }
        let mut degree = vec![0.0_f64; count];
        let edges: Vec<_> = edges
            .iter()
            .copied()
            .filter(|&(s, t)| s != t && s < count && t < count)
            .collect();
        for &(s, t) in &edges {
            degree[s] += 1.0;
            degree[t] += 1.0;
        }
        let spread = SPACING * (count as f64).sqrt();
        let bubbles: Vec<_> = ids
            .zip(&degree)
            .map(|(id, degree)| Bubble {
                x: hash(id, 2166136261) * spread,
                y: hash(id, 374761393) * spread,
                radius: 8.0 + 3.0 * degree.sqrt(),
            })
            .collect();
        let links: Vec<_> = edges
            .iter()
            .map(|&(s, t)| {
                let distance = bubbles[s].radius + bubbles[t].radius + SPACING;
                (
                    s,
                    t,
                    distance,
                    1.0 / degree[s].min(degree[t]),
                    degree[s] / (degree[s] + degree[t]),
                )
            })
            .collect();
        Self {
            radii: bubbles.iter().map(|bubble| bubble.radius + 28.0).collect(),
            bubbles,
            links,
            velocity: vec![[0.0, 0.0]; count],
            points: vec![[0.0, 0.0]; count],
            next: vec![NONE; count],
            seed: 1,
            alpha: 1.0,
            decay: 1.0 - ALPHA_MIN.powf(1.0 / 300.0),
            ..Self::default()
        }
    }

    /// Ticks until the simulation comes to rest.
    pub fn settle(&mut self) {
        while self.active() {
            self.tick();
        }
    }

    pub fn active(&self) -> bool {
        self.alpha_target > 0.0 || self.alpha >= ALPHA_MIN
    }

    pub fn pin(&mut self, index: usize, [x, y]: [f64; 2]) {
        self.pinned = Some(index);
        self.alpha_target = 0.3;
        let bubble = &mut self.bubbles[index];
        [bubble.x, bubble.y] = [x, y];
        self.velocity[index] = [0.0; 2];
    }

    pub fn release(&mut self) {
        self.alpha_target = 0.0;
        self.pinned = None;
    }

    pub fn cancel(&mut self, bubbles: Vec<Bubble>) {
        self.release();
        self.alpha = 0.0;
        self.bubbles = bubbles;
        self.velocity.fill([0.0; 2]);
    }

    pub fn tick(&mut self) {
        self.alpha += (self.alpha_target - self.alpha) * self.decay;
        let alpha = self.alpha;
        let Self {
            bubbles,
            links,
            radii,
            velocity,
            points,
            tree,
            next,
            seed,
            pinned,
            ..
        } = self;
        let mut jiggle = || {
            *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (f64::from(*seed) / 4294967296.0 - 0.5) * 1e-6
        };
        for &(s, t, distance, strength, bias) in links.iter() {
            let mut dx = bubbles[t].x + velocity[t][0] - bubbles[s].x - velocity[s][0];
            let mut dy = bubbles[t].y + velocity[t][1] - bubbles[s].y - velocity[s][1];
            if dx == 0.0 {
                dx = jiggle();
            }
            if dy == 0.0 {
                dy = jiggle();
            }
            let length = (dx * dx + dy * dy).sqrt();
            let pull = (length - distance) / length * alpha * strength;
            dx *= pull;
            dy *= pull;
            velocity[t][0] -= dx * bias;
            velocity[t][1] -= dy * bias;
            velocity[s][0] += dx * (1.0 - bias);
            velocity[s][1] += dy * (1.0 - bias);
        }

        for (point, bubble) in points.iter_mut().zip(bubbles.iter()) {
            *point = [bubble.x, bubble.y];
        }
        build_tree(tree, next, points, radii);
        for (i, [x, y]) in points.iter().copied().enumerate() {
            visit(tree, 0, &mut |quad| {
                let [mut dx, mut dy] = [quad.center[0] - x, quad.center[1] - y];
                let mut squared = dx * dx + dy * dy;
                let approximate = quad.width * quad.width / 0.81 < squared;
                if !approximate && quad.head == NONE {
                    return false;
                }
                if !approximate && quad.head == i && next[i] == NONE {
                    return true;
                }
                if dx == 0.0 {
                    dx = jiggle();
                    squared += dx * dx;
                }
                if dy == 0.0 {
                    dy = jiggle();
                    squared += dy * dy;
                }
                let distance = if squared < 1.0 {
                    squared.sqrt()
                } else {
                    squared
                };
                if approximate {
                    velocity[i][0] += dx * quad.charge * alpha / distance;
                    velocity[i][1] += dy * quad.charge * alpha / distance;
                } else {
                    let mut j = quad.head;
                    while j != NONE {
                        if j != i {
                            let force = -240.0 * alpha / distance;
                            velocity[i][0] += dx * force;
                            velocity[i][1] += dy * force;
                        }
                        j = next[j];
                    }
                }
                true
            });
        }

        for ((point, bubble), [vx, vy]) in
            points.iter_mut().zip(bubbles.iter()).zip(velocity.iter())
        {
            *point = [bubble.x + vx, bubble.y + vy];
        }
        build_tree(tree, next, points, radii);
        for (i, bubble) in bubbles.iter().enumerate() {
            let [x, y] = [bubble.x + velocity[i][0], bubble.y + velocity[i][1]];
            visit(tree, 0, &mut |quad| {
                let r = radii[i] + quad.radius;
                if quad.head == NONE {
                    let [left, top] = quad.origin;
                    return left > x + r
                        || left + quad.width < x - r
                        || top > y + r
                        || top + quad.width < y - r;
                }
                let j = quad.head;
                if j > i {
                    let mut dx = x - bubbles[j].x - velocity[j][0];
                    let mut dy = y - bubbles[j].y - velocity[j][1];
                    let mut squared = dx * dx + dy * dy;
                    if squared < r * r {
                        if dx == 0.0 {
                            dx = jiggle();
                            squared += dx * dx;
                        }
                        if dy == 0.0 {
                            dy = jiggle();
                            squared += dy * dy;
                        }
                        let length = squared.sqrt();
                        let push = (r - length) / length;
                        let weight = radii[j].powi(2) / (radii[i].powi(2) + radii[j].powi(2));
                        dx *= push;
                        dy *= push;
                        velocity[i][0] += dx * weight;
                        velocity[i][1] += dy * weight;
                        velocity[j][0] -= dx * (1.0 - weight);
                        velocity[j][1] -= dy * (1.0 - weight);
                    }
                }
                true
            });
        }

        for (i, (bubble, [vx, vy])) in bubbles.iter_mut().zip(velocity).enumerate() {
            if *pinned == Some(i) {
                // Like d3's fx/fy, a pin affects other nodes but skips integration.
                [*vx, *vy] = [0.0; 2];
                continue;
            }
            *vx = (*vx - bubble.x * 0.05 * alpha) * 0.6;
            *vy = (*vy - bubble.y * 0.05 * alpha) * 0.6;
            bubble.x += *vx;
            bubble.y += *vy;
        }
    }
}

fn hash(id: &str, seed: u32) -> f64 {
    let hash = id
        .encode_utf16()
        .fold(seed, |h, c| (h ^ u32::from(c)).wrapping_mul(16777619));
    f64::from(hash) / 4294967296.0 - 0.5
}

// d3-quadtree's integer-origin square extent and quadrant traversal order.
// Leaves sharing a position form a linked list, most recently inserted first.
struct Quad {
    origin: [f64; 2],
    width: f64,
    head: usize,
    children: [usize; 4],
    center: [f64; 2],
    charge: f64,
    radius: f64,
}

impl Quad {
    fn new(origin: [f64; 2], width: f64, head: usize) -> Self {
        Self {
            origin,
            width,
            head,
            children: [NONE; 4],
            center: [0.0; 2],
            charge: 0.0,
            radius: 0.0,
        }
    }

    fn quadrant(&self, [x, y]: [f64; 2]) -> usize {
        let half = self.width * 0.5;
        usize::from(x >= self.origin[0] + half) + 2 * usize::from(y >= self.origin[1] + half)
    }

    fn child(&self, quadrant: usize, head: usize) -> Self {
        let half = self.width * 0.5;
        let [mut x, mut y] = self.origin;
        if quadrant & 1 != 0 {
            x += half;
        }
        if quadrant & 2 != 0 {
            y += half;
        }
        Self::new([x, y], half, head)
    }
}

fn build_tree(tree: &mut Vec<Quad>, next: &mut [usize], points: &[[f64; 2]], radii: &[f64]) {
    let [mut left, mut top] = points[0];
    let [mut right, mut bottom] = points[0];
    for &[x, y] in points {
        left = left.min(x);
        right = right.max(x);
        top = top.min(y);
        bottom = bottom.max(y);
    }
    let origin = [left.floor(), top.floor()];
    let mut width = 1.0;
    while right >= origin[0] + width || bottom >= origin[1] + width {
        width *= 2.0;
    }
    tree.clear();
    next.fill(NONE);
    tree.push(Quad::new(origin, width, 0));
    for i in 1..points.len() {
        let mut current = 0;
        loop {
            let quad = &tree[current];
            let old = quad.head;
            let quadrant = quad.quadrant(points[i]);
            if old != NONE {
                if points[old] == points[i] {
                    next[i] = old;
                    tree[current].head = i;
                    break;
                }
                let old_quadrant = quad.quadrant(points[old]);
                let child = quad.child(old_quadrant, old);
                tree[current].head = NONE;
                tree[current].children[old_quadrant] = tree.len();
                tree.push(child);
            }
            let child = tree[current].children[quadrant];
            if child == NONE {
                let child = tree[current].child(quadrant, i);
                tree[current].children[quadrant] = tree.len();
                tree.push(child);
                break;
            }
            current = child;
        }
    }
    for i in (0..tree.len()).rev() {
        let head = tree[i].head;
        if head == NONE {
            let (mut weight, mut x, mut y, mut radius) = (0.0, 0.0, 0.0, 0.0_f64);
            for child in tree[i].children.into_iter().filter(|&j| j != NONE) {
                let quad = &tree[child];
                let charge = quad.charge.abs();
                weight += charge;
                x += charge * quad.center[0];
                y += charge * quad.center[1];
                radius = radius.max(quad.radius);
            }
            tree[i].center = [x / weight, y / weight];
            tree[i].charge = -weight;
            tree[i].radius = radius;
        } else {
            let mut charge = 0.0;
            let mut j = head;
            while j != NONE {
                charge -= 240.0;
                j = next[j];
            }
            tree[i].center = points[head];
            tree[i].charge = charge;
            tree[i].radius = radii[head];
        }
    }
}

fn visit(tree: &[Quad], index: usize, apply: &mut impl FnMut(&Quad) -> bool) {
    let quad = &tree[index];
    if !apply(quad) {
        for child in quad.children.into_iter().filter(|&j| j != NONE) {
            visit(tree, child, apply);
        }
    }
}

#[cfg(test)]
#[test]
fn deterministic() {
    let graph = crate::core::parse(crate::core::FIXTURE).unwrap();
    let first = Simulation::settled(&graph).bubbles;
    assert!(
        first
            .iter()
            .all(|node| node.x.is_finite() && node.y.is_finite())
    );
    assert_eq!(first, Simulation::settled(&graph).bubbles);
}
