//! Where the bubbles of the graph go: relations pull, bubbles push each other away, and those of
//! one project gather. It moves one step a frame, until it is still.

use nesso_core::Id;

/// Between two related bubbles.
const SPACING: f32 = 96.0;
/// Around a bubble, for its name.
const ROOM: f32 = 28.0;
/// The heat under which nothing moves.
const STILL: f32 = 0.001;
/// How warm it stays while a bubble is dragged, and at least gets when something changes.
const WARM: f32 = 0.3;

#[derive(Default)]
pub struct Layout {
    pub at: Vec<[f32; 2]>,
    pub radii: Vec<f32>,
    speed: Vec<[f32; 2]>,
    graph: Shape,
    /// How many relations each bubble has, and how many groups.
    degree: Vec<f32>,
    shared: Vec<f32>,
    heat: f32,
    /// The bubble being dragged, and where it was.
    held: Option<(usize, [f32; 2])>,
}

/// What the layout depends on.
#[derive(Default, PartialEq)]
pub struct Shape {
    /// In order, so that the same document always looks the same.
    pub ids: Vec<Id>,
    pub links: Vec<[usize; 2]>,
    /// The bubbles of each project.
    pub groups: Vec<Vec<usize>>,
}

impl Layout {
    /// Bubbles already there start from where they are, and a new one near one it is related to.
    pub fn update(&mut self, mut graph: Shape) {
        graph.groups.retain(|group| group.len() > 1);
        if graph == self.graph {
            return;
        }
        let count = graph.ids.len();
        let old = |i: usize| {
            let index = self.graph.ids.binary_search(&graph.ids[i]).ok()?;
            Some(self.at[index])
        };
        let mut near = vec![None; count];
        self.degree = vec![0.0; count];
        for &[a, b] in &graph.links {
            for (i, other) in [(a, b), (b, a)] {
                self.degree[i] += 1.0;
                near[i] = near[i].or_else(|| old(other));
            }
        }
        let mut new = 0.0;
        let at = (0..count).map(|i| {
            old(i).unwrap_or_else(|| {
                new += 1.0;
                let spread = SPACING * near[i].map_or((count as f32).sqrt(), |_| 1.0);
                let [x, y] = near[i].unwrap_or_default();
                let [right, down] = scatter(&graph.ids[i]);
                [x + right * spread, y + down * spread]
            })
        });
        self.at = at.collect();
        self.radii = self.degree.iter().map(|n| 8.0 + 3.0 * n.sqrt()).collect();
        self.speed = vec![[0.0; 2]; count];
        self.shared = vec![0.0; count];
        for i in graph.groups.iter().flatten() {
            self.shared[*i] += 1.0;
        }
        self.heat = self.heat.max(WARM).max(new / count.max(1) as f32);
        self.held = None;
        self.graph = graph;
    }

    pub fn index(&self, id: &str) -> Option<usize> {
        self.graph
            .ids
            .binary_search_by(|other| (**other).cmp(id))
            .ok()
    }

    pub fn id(&self, i: usize) -> &Id {
        &self.graph.ids[i]
    }

    /// `[x, y, width, height]` of a bubble.
    pub fn bounds(&self, i: usize) -> [f32; 4] {
        let ([x, y], radius) = (self.at[i], self.radii[i]);
        [x - radius, y - radius, 2.0 * radius, 2.0 * radius]
    }

    pub fn is_moving(&self) -> bool {
        self.held.is_some() || self.heat >= STILL && !self.at.is_empty()
    }

    /// Holds a bubble this far from where it was taken.
    pub fn hold(&mut self, i: usize, [x, y]: [f32; 2]) {
        let (_, from) = *self.held.get_or_insert((i, self.at[i]));
        self.at[i] = [from[0] + x, from[1] + y];
    }

    pub fn release(&mut self) {
        self.held = None;
    }

    pub fn step(&mut self) {
        let target = if self.held.is_some() { WARM } else { 0.0 };
        // From the start it is still after 300 steps.
        self.heat += (target - self.heat) * 0.0228;
        let heat = self.heat;
        // Several groups need more room between them.
        let (charge, center) = match self.graph.groups.len() {
            0 | 1 => (240.0 * heat, 0.05 * heat),
            _ => (570.0 * heat, 0.075 * heat),
        };
        let Self { at, speed, .. } = self;

        for &[a, b] in &self.graph.links {
            let way = [0, 1].map(|i| at[b][i] + speed[b][i] - at[a][i] - speed[a][i]);
            let away = way[0].hypot(way[1]).max(1.0);
            let wanted = self.radii[a] + self.radii[b] + SPACING;
            let (of_a, of_b) = (self.degree[a], self.degree[b]);
            let pull = (away - wanted) / away * heat / of_a.min(of_b);
            // The one with more relations moves less.
            let share = of_a / (of_a + of_b);
            for i in [0, 1] {
                speed[b][i] -= way[i] * pull * share;
                speed[a][i] += way[i] * pull * (1.0 - share);
            }
        }
        for group in &self.graph.groups {
            let sum = |axis: usize| group.iter().map(|i| at[*i][axis]).sum::<f32>();
            let middle = [0, 1].map(|axis| sum(axis) / group.len() as f32);
            for &i in group {
                for axis in [0, 1] {
                    let pull = 0.14 * heat / self.shared[i];
                    speed[i][axis] += (middle[axis] - at[i][axis]) * pull;
                }
            }
        }
        // Every pair, twice: written like this the compiler works on several at once, so it is
        // fast enough for thousands without a tree of the plane.
        for (from, radius) in at.iter().zip(&self.radii) {
            let room = radius + 2.0 * ROOM;
            for ((to, speed), radius) in at.iter().zip(speed.iter_mut()).zip(&self.radii) {
                let [x, y] = [to[0] - from[0], to[1] - from[1]];
                let square = (x * x + y * y).max(1.0);
                let away = square.sqrt();
                let overlap = (room + radius - away).max(0.0);
                let push = charge / square + overlap / away * 0.5;
                speed[0] += x * push;
                speed[1] += y * push;
            }
        }
        let held = self.held.map(|(i, _)| i);
        for (i, (at, speed)) in at.iter_mut().zip(speed).enumerate() {
            for axis in [0, 1] {
                speed[axis] = (speed[axis] - at[axis] * center) * 0.6;
                if held == Some(i) {
                    speed[axis] = 0.0;
                }
                at[axis] += speed[axis];
            }
        }
    }
}

/// A point around the origin, always the same for an id.
fn scatter(id: &str) -> [f32; 2] {
    [2_166_136_261, 374_761_393].map(|seed: u32| {
        let mix = |hash: u32, byte| (hash ^ u32::from(byte)).wrapping_mul(16_777_619);
        id.bytes().fold(seed, mix) as f32 / u32::MAX as f32 - 0.5
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two projects of four concepts, and one that is in none.
    fn graph() -> Shape {
        Shape {
            ids: (0..9).map(|i| format!("concept-{i}").into()).collect(),
            links: vec![[0, 1], [0, 2], [0, 3], [4, 5], [3, 4]],
            groups: vec![(0..4).collect(), (4..8).collect()],
        }
    }

    fn settled(graph: Shape) -> Layout {
        let mut layout = Layout::default();
        layout.update(graph);
        settle(&mut layout);
        layout
    }

    /// Returns how many steps it took.
    fn settle(layout: &mut Layout) -> usize {
        let steps = (0..1000).take_while(|_| {
            layout.step();
            layout.is_moving()
        });
        steps.count()
    }

    fn away(layout: &Layout, a: usize, b: usize) -> f32 {
        let ([x, y], [x2, y2]) = (layout.at[a], layout.at[b]);
        (x - x2).hypot(y - y2)
    }

    #[test]
    fn the_same_graph_always_looks_the_same_and_comes_to_rest() {
        let layout = settled(graph());
        assert!(!layout.is_moving());
        assert_eq!(layout.at, settled(graph()).at);
        for a in 0..9 {
            for b in 0..a {
                let touching = layout.radii[a] + layout.radii[b];
                assert!(away(&layout, a, b) > touching, "{a} and {b}");
            }
        }
        // The one with most relations is the largest.
        assert!(layout.radii[1..].iter().all(|r| *r < layout.radii[0]));
        // 6 and 7 have no relations, but share a project with 4.
        assert!(away(&layout, 6, 4) < away(&layout, 6, 0));
    }

    #[test]
    fn only_a_different_graph_moves_it() {
        let mut layout = settled(graph());
        let before = layout.at.clone();
        layout.update(graph());
        assert!(!layout.is_moving());

        let mut more = graph();
        more.ids.push("concept-new".into());
        more.links.push([9, 1]);
        layout.update(more);
        assert_eq!(layout.at[..9], before);
        assert!(away(&layout, 9, 1) < SPACING);
        assert!(layout.is_moving() && settle(&mut layout) < 300);
        layout.update(graph());
        assert_eq!(layout.at.len(), 9);
    }

    #[test]
    fn a_held_bubble_stays_under_the_pointer_and_the_rest_follows() {
        let mut layout = settled(graph());
        let before = layout.at.clone();
        for i in 1..=60 {
            layout.hold(0, [i as f32 * 5.0, 0.0]);
            layout.step();
        }
        assert_eq!(layout.at[0], [before[0][0] + 300.0, before[0][1]]);
        assert_ne!(layout.at[1], before[1]);
        assert!(layout.is_moving());
        layout.release();
        assert!(settle(&mut layout) < 400);
    }
}
