//! The panel on the right when nothing is selected on the graph: the groups and projects, to
//! choose which concepts stand out and which are hidden.

use crate::{
    filter::{Filter, Mark, Part, Place},
    import::count,
    window::Nesso,
};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::list_row::{ControlSize, ListRow, State};
use nesso_ui::components::panel_header::{title, window_header};
use nesso_ui::{OUTLINES, ScrollBar, Theme, icons, outline_color};
use rune::{Color, El, ScrollSpec, Tx, col, el, icon, row, text};

/// How far the rows are from the left, past the buttons that open the groups.
const INDENT: f32 = 24.0;

/// A row, before it is drawn.
struct Row<'a> {
    part: Part,
    name: &'a str,
    concepts: Option<usize>,
    color: Option<Color>,
    /// The concept under the pointer in the graph is here.
    is_lit: bool,
}

pub fn view(nesso: &Nesso, theme: &'static Theme, end: f32) -> El {
    let graph = &nesso.graph;
    let places = &graph.places;
    let hovered = graph.hovered_concept();
    let has_hovered = |place: &Place| hovered.is_some_and(|i| place.concepts.contains(&i));
    let outlines = graph.filter.outlines(places, OUTLINES);

    let mut rows = Vec::new();
    let groups = places.groups.iter();
    let groups = groups.map(|(id, name)| (Some(id.clone()), &**name));
    for (id, name) in groups.chain([(None, "Ungrouped")]) {
        let ours = || places.projects.iter().filter(|place| place.group == id);
        let part = Part::Group(id.clone());
        let is_empty = ours().next().is_none();
        if id.is_none() && is_empty && graph.filter.mark(&part).is_none() {
            continue;
        }
        let is_open = !graph.closed.contains(&id);
        let heading = Row {
            part,
            name,
            concepts: None,
            color: None,
            is_lit: !is_open && ours().any(has_hovered),
        };
        let group = id.clone();
        let toggle = move |nesso: &mut Nesso| {
            let closed = &mut nesso.graph.closed;
            if !closed.remove(&group) {
                closed.insert(group.clone());
            }
        };
        let arrow = if is_open {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        };
        let arrow = icon_button(arrow, name).side(INDENT).on_press(toggle);
        rows.push(heading.view(nesso, theme, Some(arrow.build(theme).expanded(is_open))));
        if !is_open {
            continue;
        }
        if is_empty {
            let line = text("No projects").font(theme.ty.small);
            let line = line.color(theme.c.text_muted);
            rows.push(row().w_full().pl(INDENT + 8.0).py(6.0).child(line));
        }
        for place in ours() {
            let outline = outlines.iter().find(|(it, _)| it.id == place.id);
            let project = Row {
                part: Part::Project(Some(place.id.clone())),
                name: &place.name,
                concepts: Some(place.concepts.len()),
                color: outline.map(|(_, color)| outline_color(*color)),
                is_lit: has_hovered(place),
            };
            rows.push(project.view(nesso, theme, None));
        }
    }
    let in_none = places.in_none();
    let alone = in_none.iter().filter(|it| **it).count();
    let part = Part::Project(None);
    if alone > 0 || graph.filter.mark(&part).is_some() {
        let none = Row {
            part,
            name: "No project",
            concepts: Some(alone),
            color: None,
            is_lit: hovered.is_some_and(|i| in_none[i]),
        };
        rows.push(none.view(nesso, theme, None));
    }

    let heading = text("Projects").font(theme.ty.ui.lh(16.0));
    let clear = (!graph.filter.is_empty()).then(|| {
        let clear = Button::new("Clear").variant(ButtonVariant::Ghost);
        let clear = clear.control_size(ControlSize::Small);
        clear
            .on_press(|nesso: &mut Nesso| nesso.graph.filter = Filter::default())
            .build(theme)
    });
    let heading = row()
        .w_full()
        .h(24.0)
        .center_y()
        .child(heading.color(theme.c.text_muted).grow(1.0))
        .children(clear);
    let content = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(20.0)
        .gap(6.0)
        .scroll(ScrollSpec::default())
        .child(heading)
        .child(
            col()
                .role("list")
                .label("Projects")
                .w_full()
                .gap(2.0)
                .children(rows),
        )
        .scroll_bar(theme);
    col()
        .w_full()
        .h_full()
        .child(window_header(
            theme,
            (0.0, end),
            title(theme, "Graph"),
            None,
        ))
        .child(content)
}

impl Row<'_> {
    /// `arrow` opens and closes it.
    fn view(self, nesso: &Nesso, theme: &'static Theme, arrow: Option<El>) -> El {
        let Self { part, name, .. } = self;
        let c = &theme.c;
        let graph = &nesso.graph;
        let mark = graph.filter.mark(&part);
        let looks_hidden = graph.filter.is_hidden(&graph.places, &part);
        let is_hidden = mark == Some(Mark::Hidden);

        let state = mark.map(|mark| match mark {
            Mark::Included => "included".into(),
            Mark::Hidden => "hidden".into(),
        });
        let concepts = self.concepts.map(|n| count(n, "concept"));
        let label = [Some(name.to_owned()), state, concepts];
        let label: Vec<_> = label.into_iter().flatten().collect();
        let ink = match part {
            Part::Project(Some(_)) => c.text_base,
            _ => c.text_muted,
        };
        let shown = name.to_owned();
        let title = move |font, _| {
            let title = text(shown).font(font).truncate();
            title
                .color(ink)
                .opacity(if looks_hidden { 0.5 } else { 1.0 })
        };
        let toggle = |mark| {
            let part = part.clone();
            move |nesso: &mut Nesso| nesso.graph.filter.toggle(part.clone(), mark)
        };
        let (eye, act) = if is_hidden {
            (&icons::EYE_OFF, "Show")
        } else {
            (&icons::EYE, "Hide")
        };
        let eye = icon_button(eye, format!("{act} {name}"))
            .side(INDENT)
            .on_press(toggle(Mark::Hidden));
        let rest = if is_hidden { 1.0 } else { 0.0 };
        let mut row = ListRow::new(label.join(", "))
            .control_size(ControlSize::Small)
            .title_with(title)
            .trailing(rune::row().group_opacity(rest, 1.0).child(eye.build(theme)))
            .on_press(toggle(Mark::Included));
        if self.is_lit {
            row = row.state(State::Hover);
        }
        if let Some(color) = self.color {
            row = row.trailing_accessory(el().size(8.0, 8.0).radius(4.0).fill(color));
        }
        if mark == Some(Mark::Included) {
            row = row.trailing_accessory(icon(&icons::CHECK, 14.0).color(c.icon_base));
        }
        let point = {
            let part = part.clone();
            move |nesso: &mut Nesso, is_on: bool, _: &mut Tx| {
                let pointed = &mut nesso.graph.pointed;
                if is_on {
                    *pointed = Some(part.clone());
                } else {
                    pointed.take_if(|it| *it == part);
                }
            }
        };
        let left = point.clone();
        let row = row.build(theme).shrink().min_w(0.0);
        let row = row
            .hover_group()
            .on_hover_change(point.clone())
            .on_focus_within_change(point)
            // It can go away under the pointer.
            .on_unmount(move |nesso: &mut Nesso, tx| left(nesso, false, tx));
        let space = || el().w(INDENT);
        let line = rune::row().key(format!("{part:?}")).w_full().center_y();
        line.child(arrow.unwrap_or_else(space)).child(row)
    }
}
