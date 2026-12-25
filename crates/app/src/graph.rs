//! The graph: every concept, also those in no project, in the center when no project is open.

use crate::{
    connections::kind,
    details::{self, Details},
    explorer::name,
    filter::{Filter, Part, Place, Places},
    layout::{Layout, Shape},
    search,
    window::{Nesso, show_all},
};
use nesso_core::{Document, Id, Record};
use nesso_host::{ordered, records};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::list_row::ControlSize;
use nesso_ui::components::scene::{
    Action, Camera, DragPhase, Layer, SceneEvent, Targets, scene, with_controls,
};
use nesso_ui::{OUTLINES, Theme, icons, outline_color, plural, t};
use rune::{Color, El, TextStyle, Tx};
use std::{
    collections::{BTreeMap, BTreeSet},
    f32::consts::{FRAC_PI_2, TAU},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

pub struct Graph {
    pub camera: Rc<Camera>,
    pub layout: Layout,
    /// In the order of the layout, as the relations.
    names: Vec<String>,
    relations: Vec<Relation>,
    pub hovered: Option<String>,
    pub places: Places,
    pub filter: Filter,
    /// The groups closed in the panel; None for the projects without one.
    pub closed: BTreeSet<Option<Id>>,
    /// The row of the panel under the pointer, or with the focus.
    pub pointed: Option<Part>,
    /// The filter of the last time everything was shown: the camera keeps to it, so that filtering
    /// moves nothing.
    framed: Filter,
    /// What was selected, which the camera doesn't have to show again.
    shown: Vec<String>,
    /// The last frame in which it moved.
    frame: u64,
}

/// How wide the outline of a project is.
const RING: f32 = 4.0;
/// How much is left of the color of what the filter doesn't match.
const UNFOCUSED: f32 = 0.2;

struct Relation {
    id: String,
    ends: [usize; 2],
    /// Its type, or nothing.
    kind: String,
}

impl Graph {
    pub fn new() -> Self {
        Self {
            camera: Rc::new(Camera::following()),
            layout: Layout::default(),
            names: Vec::new(),
            relations: Vec::new(),
            hovered: None,
            places: Places::default(),
            filter: Filter::default(),
            closed: BTreeSet::new(),
            pointed: None,
            framed: Filter::default(),
            shown: Vec::new(),
            frame: 0,
        }
    }

    #[cfg(test)]
    pub fn bounds(&self, name: &str) -> [f32; 4] {
        let i = self.names.iter().position(|it| it == name);
        self.layout.bounds(i.unwrap())
    }

    /// Brings it up to date with the document and the selection, if it is what the center shows.
    pub fn show(&mut self, document: &Document, details: &Details, open: Option<&str>) {
        if open.is_some() {
            self.layout.release();
            self.hovered = None;
            self.pointed = None;
            self.shown.clear();
            return;
        }
        self.update(document, &details.concepts);
        if let [id] = &details.selected[..]
            && !self.shown.contains(id)
            && let Some(i) = self.layout.index(id)
        {
            self.camera.reveal(self.layout.bounds(i));
        }
        self.shown.clone_from(&details.selected);
    }

    fn update(&mut self, document: &Document, concepts: &[Arc<Record>]) {
        let mut concepts: Vec<_> = concepts.iter().collect();
        concepts.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        self.names = concepts.iter().map(|it| name(it).to_owned()).collect();
        let ids: Vec<Id> = concepts.iter().map(|it| it.id.clone()).collect();
        let index = |record: &Record, end| ids.binary_search(record.reference(end)?).ok();
        self.relations.clear();
        for relation in records(document, "relation", None) {
            let ends = (index(&relation, "source"), index(&relation, "target"));
            // A line can't show one from a concept to itself.
            if let (Some(source), Some(target)) = ends
                && source != target
            {
                self.relations.push(Relation {
                    id: relation.id.to_string(),
                    ends: [source, target],
                    kind: kind(document, &relation),
                });
            }
        }
        let mut groups = BTreeMap::<Id, Vec<usize>>::new();
        for membership in records(document, "membership", None) {
            let project = membership.reference("project").cloned();
            if let (Some(project), Some(concept)) = (project, index(&membership, "concept")) {
                groups.entry(project).or_default().push(concept);
            }
        }
        let place = |record: Arc<Record>| Place {
            name: name(&record).into(),
            group: record.reference("group").cloned(),
            concepts: groups.get(&record.id).cloned().unwrap_or_default(),
            id: record.id.clone(),
        };
        let headings = ordered(document, "group").into_iter();
        let projects = ordered(document, "project").into_iter();
        self.places = Places {
            groups: headings
                .map(|it| (it.id.clone(), name(&it).into()))
                .collect(),
            projects: projects.map(place).collect(),
            concepts: ids.len(),
        };
        self.filter.prune(&self.places);
        self.framed.prune(&self.places);
        let groups_left = &self.places.groups;
        self.closed.retain(|group| match group {
            Some(id) => groups_left.iter().any(|(group, _)| group == id),
            None => true,
        });
        self.layout.update(Shape {
            links: self.relations.iter().map(|it| it.ends).collect(),
            groups: groups.into_values().collect(),
            ids,
        });
    }

    /// Replaces the filter, and brings what matches into view.
    pub fn show_only(&mut self, filter: Filter) {
        self.framed = filter.clone();
        self.filter = filter;
        self.camera.refit();
    }

    /// The concepts that match the filter, or if there are none all those it doesn't hide.
    pub fn show_all(&mut self) {
        self.framed = self.filter.clone();
        self.follow();
        self.camera.show_all();
    }

    fn follow(&self) {
        let mut shown = self.framed.matching(&self.places);
        if !shown.contains(&true) {
            shown = self.framed.visible(&self.places);
        }
        let shown = (0..shown.len()).filter(|i| shown[*i]);
        self.camera.follow(shown.map(|i| self.layout.bounds(i)));
    }

    /// The concept under the pointer.
    pub fn hovered_concept(&self) -> Option<usize> {
        self.layout.index(self.hovered.as_ref()?)
    }

    /// The ids of the concepts that the filter hides, unless they are selected.
    pub fn hidden(&self, selected: &[String]) -> BTreeSet<&str> {
        let visible = self.filter.visible(&self.places);
        let hidden = (0..visible.len()).filter(|i| !visible[*i]);
        let hidden = hidden.map(|i| &**self.layout.id(i));
        hidden
            .filter(|id| !selected.iter().any(|it| it == id))
            .collect()
    }
}

/// Moves it one step a frame, until it is still. Returns whether it moved.
pub fn poll(nesso: &mut Nesso, tx: &mut Tx) -> bool {
    let graph = &mut nesso.graph;
    if nesso.explorer.open.is_some() || !graph.layout.is_moving() {
        return false;
    }
    tx.wake_after(Duration::ZERO);
    // Rune can ask more than once in a frame.
    let moves = graph.frame != tx.frame_id();
    if moves {
        graph.frame = tx.frame_id();
        graph.layout.step();
    }
    moves
}

fn on_event(nesso: &mut Nesso, event: SceneEvent, _: &mut Tx) {
    match (event.action, event.id) {
        (Action::Click { double: true }, Some(id)) => search::open_concept(nesso, &id),
        (Action::Click { .. }, id) => {
            // It is already in view, and moving it would make a double click miss.
            nesso.graph.shown = id.iter().cloned().collect();
            details::select(nesso, id);
        }
        (Action::Toggle, id) => details::toggle(nesso, id),
        (Action::Enclose(ids), _) => details::select(nesso, ids),
        (Action::Drag { by, phase }, id) => {
            let layout = &mut nesso.graph.layout;
            match (phase, id.and_then(|id| layout.index(&id))) {
                (DragPhase::Move, Some(i)) => layout.hold(i, by),
                _ => layout.release(),
            }
        }
    }
}

/// Of bubbles and lines: in the background, as usual, under the pointer, or in evidence.
#[derive(Clone, Copy)]
struct Look {
    line: Color,
    width: f32,
    fill: Color,
    border: Color,
    name: Color,
}

pub fn view(nesso: &Nesso, theme: &'static Theme) -> El {
    let graph = &nesso.graph;
    if graph.names.is_empty() {
        let (title, text) = (t!("graph.empty.title"), t!("graph.empty.text"));
        return empty_state(theme, title, text, None);
    }
    let layers = layers(
        graph,
        theme,
        &nesso.details.selected,
        graph.hovered.as_ref(),
        graph.pointed.as_ref(),
    );
    let on_hover = |nesso: &mut Nesso, id| nesso.graph.hovered = id;
    let (camera, filter) = (&graph.camera, &graph.filter);
    graph.follow();
    let scene = scene(theme, camera, layers, "", None, Some(on_hover), on_event);
    let buttons = (!filter.is_empty()).then(|| filter_button(filter, &graph.places).build(theme));
    let buttons = buttons.into_iter().collect();
    with_controls(theme, camera, t!("show-all"), show_all, buttons, scene)
}

/// Everything in it, with these selected, and this under the pointer or its row in the panel.
pub fn layers(
    graph: &Graph,
    theme: &'static Theme,
    selected: &[String],
    hovered: Option<&String>,
    part: Option<&Part>,
) -> Vec<Layer> {
    let c = &theme.c;
    let Graph {
        layout,
        names,
        relations,
        places,
        filter,
        ..
    } = graph;
    let selected: BTreeSet<_> = selected.iter().collect();
    let index = |id: &String| layout.index(id);
    let chosen: BTreeSet<_> = selected.iter().filter_map(|id| index(id)).collect();
    let pointed_at = hovered.and_then(index);

    let usual = Look {
        line: c.border_active,
        width: 0.75,
        fill: c.bg_deep,
        border: c.border_active,
        name: c.text_base,
    };
    let fade = |color: Color, part| c.bg_base.mix(color, part);
    let fades = |look: Look, part| Look {
        line: fade(look.line, part),
        fill: fade(look.fill, part),
        border: fade(look.border, part),
        name: fade(look.name, part),
        ..look
    };
    let lit = Look {
        line: c.text_base,
        width: 1.25,
        fill: c.bg_icon_button_contrast,
        border: c.bg_icon_button_contrast,
        name: c.text_base,
    };
    let pointed = Look {
        border: c.text_base,
        ..usual
    };
    let looks = [fades(usual, 0.4), usual, pointed, lit];
    let [faded, usual, pointed, lit] = [0, 1, 2, 3];
    // First, so under the others, those that the filter leaves in the background.
    let looks = [looks.map(|look| fades(look, UNFOCUSED)), looks];
    let mut focus = filter.in_focus(places, part);
    let mut shown = filter.visible(places);
    for i in &chosen {
        (focus[*i], shown[*i]) = (true, true);
    }

    let rest = if selected.is_empty() { usual } else { faded };
    let mut bubbles = vec![rest; names.len()];
    let mut lines = [const { [const { Vec::new() }; 4] }; 2];
    // Two relations between the same concepts share a line, and so the place of their types.
    let mut kinds = BTreeMap::<_, Vec<&str>>::new();
    for Relation { id, ends, kind } in relations {
        if !ends.iter().all(|i| shown[*i]) {
            continue;
        }
        let is_near = selected.contains(id) || ends.iter().any(|i| chosen.contains(i));
        if is_near {
            for i in ends {
                bubbles[*i] = usual;
            }
        }
        let is_itself = hovered == Some(id) || selected.contains(id);
        let lines = &mut lines[usize::from(is_itself || ends.iter().all(|i| focus[*i]))];
        if is_near || is_itself || pointed_at.is_some_and(|i| ends.contains(&i)) {
            lines[lit].push((id, ends));
            kinds.entry(ends).or_default().push(kind);
        } else {
            lines[rest].push((id, ends));
        }
    }
    if let Some(i) = pointed_at {
        bubbles[i] = pointed;
    }
    for i in chosen {
        bubbles[i] = lit;
    }

    let mut layers = Vec::new();
    let lines = lines.into_iter().flatten();
    for (at, (look, lines)) in looks.as_flattened().iter().zip(lines).enumerate() {
        // Over the lines in the background, which would cut them, and under the others.
        if at == 4 {
            let fade = |color| fade(color, UNFOCUSED);
            layers.extend(rings(graph, &focus, &shown, fade));
        }
        let (mut curves, mut triangles, mut ids) = (Vec::new(), Vec::new(), Vec::new());
        for (id, ends) in lines {
            if let Some((curve, triangle)) = arrow(layout, *ends) {
                curves.push(curve);
                triangles.push(triangle);
                ids.push(id.clone());
            }
        }
        layers.push(Layer::Curves {
            curves,
            targets: Targets { ids, drag: false },
            width: look.width,
            color: look.line,
        });
        layers.push(Layer::Triangles {
            triangles,
            color: look.line,
        });
    }
    let in_none = places.in_none();
    for (at, look) in looks.as_flattened().iter().enumerate() {
        let is_ours = |i: &usize| shown[*i] && bubbles[*i] + 4 * usize::from(focus[*i]) == at;
        let ours: Vec<_> = (0..names.len()).filter(is_ours).collect();
        let (alone, others): (Vec<usize>, Vec<_>) = ours.iter().partition(|i| in_none[**i]);
        for (ours, dashed) in [(others, false), (alone, true)] {
            layers.push(Layer::Rects {
                rects: ours.iter().map(|i| layout.bounds(*i)).collect(),
                targets: Targets {
                    ids: ours.iter().map(|i| layout.id(*i).to_string()).collect(),
                    drag: true,
                },
                // More than any, so they are round.
                radius: 1000.0,
                color: Some(look.fill),
                border: Some((1.0, look.border)),
                dashed,
            });
        }
        let under = |i: &usize| {
            let [x, y] = layout.at[*i];
            [x, y + layout.radii[*i] + 11.0]
        };
        layers.push(Layer::Texts {
            points: ours.iter().map(under).collect(),
            texts: ours.iter().map(|i| names[*i].clone()).collect(),
            style: TextStyle::new(12.0, 400.0),
            width: 180.0,
            color: look.name,
            strikethrough: false,
            hides: at % 4 == rest,
            edge: Some((c.bg_base, 0.0)),
        });
    }
    let middle = |&&[from, to]: &&[usize; 2]| {
        let [a, b] = [from, to].map(|i| layout.at[i]);
        // With one in the other direction, each is nearer to where it goes.
        let part = if kinds.contains_key(&[to, from]) {
            0.6
        } else {
            0.5
        };
        [0, 1].map(|axis| a[axis] + (b[axis] - a[axis]) * part)
    };
    layers.push(Layer::Texts {
        points: kinds.keys().map(middle).collect(),
        texts: kinds.values().map(|kinds| kinds.join(", ")).collect(),
        style: theme.ty.small_medium,
        width: 180.0,
        color: c.text_muted,
        strikethrough: false,
        hides: false,
        edge: Some((c.bg_base, 0.5)),
    });
    layers
}

/// Says what the filter does, and clears it.
fn filter_button(filter: &Filter, places: &Places) -> Button {
    let label = match filter.count(places) {
        (0, 0) => t!("filter.on").into(),
        (0, hidden) => plural!("filter.hidden", hidden),
        (included, 0) => plural!("filter.included", included),
        (included, hidden) => [
            plural!("filter.included", included),
            plural!("filter.also-hidden", hidden),
        ]
        .join(", "),
    };
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .icon(&icons::X)
        .help(t!("filter.clear"))
        .on_press(|nesso: &mut Nesso| nesso.graph.filter = Filter::default())
}

/// Around each concept, a piece for each of its projects that are included.
fn rings(
    graph: &Graph,
    focus: &[bool],
    shown: &[bool],
    fade: impl Fn(Color) -> Color,
) -> Vec<Layer> {
    let outlines = graph.filter.outlines(&graph.places, OUTLINES);
    let mut shared = vec![Vec::new(); shown.len()];
    for (at, (place, _)) in outlines.iter().enumerate() {
        for i in place.concepts.iter().filter(|i| shown[**i]) {
            shared[*i].push(at);
        }
    }
    let mut arcs = vec![[const { Vec::new() }; 2]; outlines.len()];
    for (i, shared) in shared.iter().enumerate() {
        let part = 1.0 / shared.len() as f32;
        for (piece, at) in shared.iter().enumerate() {
            let piece = [piece as f32 * part, (piece + 1) as f32 * part];
            let arc = ring(&graph.layout, i, 2.0 + RING / 2.0, piece);
            arcs[*at][usize::from(focus[i])].push(arc);
        }
    }
    let colors = outlines.iter().map(|(_, color)| outline_color(*color));
    let layers = colors
        .zip(arcs)
        .flat_map(|(color, arcs)| [fade(color), color].into_iter().zip(arcs));
    let layers = layers.map(|(color, arcs)| Layer::Arcs {
        arcs,
        width: RING,
        color,
    });
    layers.collect()
}

/// This part of a circle at this distance from the edge of a bubble, clockwise from the top.
fn ring(layout: &Layout, i: usize, away: f32, part: [f32; 2]) -> [f32; 5] {
    let ([x, y], radius) = (layout.at[i], layout.radii[i] + away);
    let [start, end] = part.map(|part| part * TAU - FRAC_PI_2);
    [x, y, radius, start, end]
}

/// A line from the first bubble to the edge of the second, and its tip. None if they touch.
fn arrow(layout: &Layout, [from, to]: [usize; 2]) -> Option<([f32; 8], [f32; 6])> {
    let ([x, y], [x2, y2]) = (layout.at[from], layout.at[to]);
    let away = (x2 - x).hypot(y2 - y);
    let length = away - layout.radii[to] - 1.5;
    if length <= layout.radii[from] {
        return None;
    }
    let [dx, dy] = [(x2 - x) / away, (y2 - y) / away];
    let point = |along: f32, aside: f32| [x + dx * along - dy * aside, y + dy * along + dx * aside];
    let [end, left, right] = [
        point(length, 0.0),
        point(length - 5.4, 2.6),
        point(length - 5.4, -2.6),
    ];
    let line = [x, y, x, y, end[0], end[1], end[0], end[1]];
    let tip = [end[0], end[1], left[0], left[1], right[0], right[1]];
    Some((line, tip))
}
