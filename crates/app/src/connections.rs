//! The connections of the selected concept, and the details of a relation.

use crate::{
    details::{go, list},
    explorer::name,
    window::Nesso,
};
use nesso_core::{Document, Fields, Id, Record, Value};
use nesso_ui::components::choice::{Choice, ComboboxState, choice};
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::list_row::{ControlSize, ListRow};
use nesso_ui::components::text_field::field;
use nesso_ui::{Theme, icons};
use rune::{El, Span, col, icon, rich, row, text};
use serde_json::{Value as Json, json};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Default)]
pub struct Connections {
    /// Those of the selected concept: first the ones the open project shows, then by name.
    all: Vec<Connection>,
    /// The type of the selected relation, or nothing.
    kind: String,
    /// The names of the types in use.
    kinds: Vec<String>,
    choice: ComboboxState,
}

struct Connection {
    relation: String,
    kind: String,
    other: Arc<Record>,
    /// Whether it goes from the selected concept to the other.
    leaves: bool,
    /// Whether the other concept is in the open project.
    here: bool,
}

impl Connections {
    /// `concepts` are those of the open project, and `changed` is whether the subject is another.
    pub fn show(
        &mut self,
        document: &Document,
        subject: Option<&Record>,
        concepts: &[Arc<Record>],
        changed: bool,
    ) {
        if changed {
            self.choice = ComboboxState::default();
        }
        let here: BTreeSet<&Id> = concepts.iter().map(|concept| &concept.id).collect();
        let relations = |filter| {
            let relations = document.list("relation", &filter);
            relations.expect("the core declares relations with these fields")
        };
        let every = relations(Fields::new());
        let kinds: BTreeSet<_> = every.iter().map(|each| kind(document, each)).collect();
        self.kinds = kinds.into_iter().filter(|kind| !kind.is_empty()).collect();
        self.kind = subject
            .map(|record| kind(document, record))
            .unwrap_or_default();
        self.all.clear();
        let concept = subject.filter(|record| *record.type_name == *"concept");
        for (end, far) in [("source", "target"), ("target", "source")] {
            let Some(concept) = concept else { break };
            for relation in relations([(end.into(), Value::Ref(concept.id.clone()))].into()) {
                let other = relation.reference(far).and_then(|id| document.get(id));
                self.all.extend(other.map(|other| Connection {
                    relation: relation.id.to_string(),
                    kind: kind(document, &relation),
                    other: other.clone(),
                    leaves: end == "source",
                    here: here.contains(&other.id),
                }));
            }
        }
        self.all
            .sort_by_cached_key(|c| (!c.here, name(&c.other).to_lowercase(), c.kind.clone()));
    }
}

/// The name of its type, if it has one.
fn kind(document: &Document, relation: &Record) -> String {
    let found = relation.reference("type").and_then(|id| document.get(id));
    let name = found.and_then(|found| found.text("name"));
    name.unwrap_or_default().trim().to_owned()
}

/// Nothing without connections.
pub fn view(nesso: &Nesso, theme: &'static Theme) -> Option<El> {
    let all = &nesso.details.connections.all;
    let rows = all
        .iter()
        .map(|connection| connection_row(theme, connection));
    (!all.is_empty()).then(|| list(theme, "Connections", rows))
}

/// It opens the other concept.
fn connection_row(theme: &'static Theme, connection: &Connection) -> El {
    let Connection { kind, here, .. } = connection;
    let other = name(&connection.other);
    // The type reads in the direction of the arrow.
    let (title, start) = match (kind.is_empty(), connection.leaves) {
        (true, _) => (other.to_owned(), 0),
        (_, true) => (format!("{kind} {other}"), 0),
        (_, false) => (format!("{other} {kind}"), other.len() + 1),
    };
    let arrow = if connection.leaves {
        &icons::ARROW_RIGHT
    } else {
        &icons::ARROW_LEFT
    };
    let ink = if *here {
        theme.c.text_base
    } else {
        theme.c.text_muted
    };
    let (shown, bold) = (title.clone(), Span::new(start, start + kind.len()).bold());
    let row = ListRow::new(title)
        .key(&*connection.relation)
        .title_with(move |font, _| rich(shown, vec![bold]).font(font).color(ink).w_full())
        .leading(icon(arrow, 14.0).color(theme.c.icon_muted));
    if !here {
        return row.build(theme).help("Not in this project");
    }
    let id = connection.other.id.to_string();
    row.on_press(move |nesso: &mut Nesso| {
        go(nesso, nesso.explorer.open.clone(), Some(id.clone()));
    })
    .build(theme)
}

/// What the panel says of the selected relation, before its projects.
pub fn relation(
    nesso: &Nesso,
    theme: &'static Theme,
    relation: &Record,
    overlays: &mut Vec<El>,
) -> [El; 2] {
    let connections = &nesso.details.connections;
    let change = |nesso: &mut Nesso, mut fields: Json| {
        fields["id"] = json!(nesso.details.selected);
        nesso.run("relation.update", fields);
    };
    let kind = Choice {
        key: "relation-type",
        label: "Type",
        value: &connections.kind,
        names: &connections.kinds,
        create: |name| format!("Create “{name}”"),
        clear: "Clear type",
    };
    let kind = choice(
        theme,
        &connections.choice,
        |nesso: &mut Nesso| &mut nesso.details.connections.choice,
        kind,
        move |nesso: &mut Nesso, name, tx| {
            change(nesso, json!({ "type": name }));
            // The field would keep the keys of undo for itself.
            tx.blur();
        },
        overlays,
    );
    let ends = ["source", "target"].map(|end| relation.reference(end).map(|id| id.to_string()));
    let rows = ["From", "To"]
        .into_iter()
        .zip(&ends)
        .filter_map(|(end, id)| {
            let mut concepts = nesso.details.concepts.iter();
            let concept = name(concepts.find(|concept| Some(&*concept.id) == id.as_deref())?);
            let (shown, id) = (concept.to_owned(), id.clone());
            let end_name = text(end)
                .font(theme.ty.ui)
                .color(theme.c.text_muted)
                .w(34.0);
            let row = ListRow::new(format!("{end} {concept}"))
                .control_size(ControlSize::Small)
                .leading(end_name)
                .title_with(move |_, ink| text(shown).font(theme.ty.ui_medium).color(ink).wrap())
                .on_press(move |nesso: &mut Nesso| {
                    go(nesso, nesso.explorer.open.clone(), id.clone());
                });
            Some(row.build(theme).key(end).px(10.0))
        });
    let rows = col().role("list").label("Concepts").children(rows);
    let [source, target] = ends.clone();
    let invert = icon_button(&icons::ARROW_UP_DOWN, "Invert").on_press(move |nesso: &mut Nesso| {
        change(nesso, json!({ "source": target, "target": source }));
    });
    let concepts = row()
        .w_full()
        .gap(4.0)
        .center_y()
        .child(rows.grow(1.0).shrink().min_w(0.0))
        .child(invert.build(theme));
    [kind, field(theme, "Concepts", concepts)]
}
