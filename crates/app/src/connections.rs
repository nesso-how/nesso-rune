//! The connections of the selected concept, and the details of a relation.

use crate::{
    details::{list, run_each, select},
    explorer::name,
    window::Nesso,
};
use nesso_core::{Document, Fields, Id, Record, Value};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::choice::{Choice, ComboboxState, choice};
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::list_row::{ControlSize, ListRow};
use nesso_ui::components::text_field::field;
use nesso_ui::{Theme, icons};
use rune::{El, Span, Tx, col, icon, rich, row, text};
use serde_json::{Value as Json, json};
use std::{collections::BTreeSet, sync::Arc};

/// The field with the type of the selected relation.
const TYPE: &str = "relation-type";

#[derive(Default)]
pub struct Connections {
    /// Those of the selected concept: first the ones the open project shows, then by name.
    all: Vec<Connection>,
    /// The type of the selected relations, or nothing. None if they have several, or if there is
    /// anything else.
    kind: Option<String>,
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
    /// `concepts` are those of the open project, and `changed` is whether the subjects are others.
    pub fn show(
        &mut self,
        document: &Document,
        subjects: &[Arc<Record>],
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
        let first = subjects.first();
        let same = |record: &Arc<Record>| {
            let kind = first.and_then(|first| first.reference("type"));
            *record.type_name == *"relation" && record.reference("type") == kind
        };
        let first = first.filter(|_| subjects.iter().all(same));
        self.kind = first.map(|relation| kind(document, relation));
        self.all.clear();
        let concept = match subjects {
            [subject] if *subject.type_name == *"concept" => Some(subject),
            _ => None,
        };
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

/// Connects the selected concept to a new one with this name, or to the one with this id, and
/// selects the relation, with the cursor in its type. The other concept joins the open project, all
/// in one undo step.
pub fn connect(nesso: &mut Nesso, to: Result<&str, &str>, tx: &mut Tx) {
    let details = &nesso.details;
    let source = details.concept().map(|concept| concept.id.clone());
    let project = nesso.explorer.open.clone();
    let is_other = |concept: &Record| to == Err(&*concept.id);
    let here = details.concepts.iter().any(|concept| is_other(concept));
    // Another without a type would be refused.
    let mut same = details.connections.all.iter();
    let same = same.find(|c| c.leaves && c.kind.is_empty() && is_other(&c.other));
    let same = same.map(|connection| json!({ "id": connection.relation }));
    let relation = nesso.change(|storage, person| {
        storage.transaction("relation.create", person, |commands| {
            let target = match to {
                Ok(name) => {
                    let concept = json!({ "name": name, "project": project });
                    commands.run("concept.create", concept)?["id"].clone()
                }
                Err(id) => json!(id),
            };
            if to.is_err() && !here {
                let joins = json!({ "project": project, "concept": target });
                commands.run("project.add-concept", joins)?;
            }
            let ends = json!({ "source": source.as_deref(), "target": target });
            same.map_or_else(|| commands.run("relation.create", ends), Ok)
        })
    });
    if let Some(relation) = relation {
        select(nesso, relation["id"].as_str().map(str::to_owned));
        tx.focus_when_shown(TYPE, false);
    }
}

/// The name of its type, if it has one.
pub fn kind(document: &Document, relation: &Record) -> String {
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
        select(nesso, Some(id.clone()));
    })
    .build(theme)
}

/// The type of the selected relations, if they have the same, and what they connect.
pub fn relations(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) -> Vec<El> {
    let connections = &nesso.details.connections;
    let Some(value) = &connections.kind else {
        return Vec::new();
    };
    let kind = Choice {
        key: TYPE,
        label: "Type",
        value,
        names: &connections.kinds,
        create: |name| format!("Create “{name}”"),
        clear: "Clear type",
    };
    let kind = choice(
        theme,
        &connections.choice,
        |nesso: &mut Nesso| &mut nesso.details.connections.choice,
        kind,
        |nesso: &mut Nesso, name, tx| {
            update(nesso, |_| json!({ "type": name }));
            // The field would keep the keys of undo for itself.
            tx.blur();
        },
        overlays,
    );
    let invert = |nesso: &mut Nesso| {
        update(nesso, |relation| {
            let [source, target] = ends(relation);
            json!({ "source": target, "target": source })
        });
    };
    let mut selected = nesso.details.selected_relations();
    let (Some(relation), None) = (selected.next(), selected.next()) else {
        let button = Button::new("Invert").variant(ButtonVariant::Outline);
        return vec![kind, button.on_press(invert).build(theme)];
    };
    let rows = ["From", "To"].into_iter().zip(ends(relation));
    let rows = rows.filter_map(|(end, id)| {
        let mut concepts = nesso.details.concepts.iter();
        let concept = name(concepts.find(|concept| Some(&*concept.id) == id)?);
        let (shown, id) = (concept.to_owned(), id.map(str::to_owned));
        let end_name = text(end)
            .font(theme.ty.ui)
            .color(theme.c.text_muted)
            .w(34.0);
        let row = ListRow::new(format!("{end} {concept}"))
            .control_size(ControlSize::Small)
            .leading(end_name)
            .title_with(move |_, ink| text(shown).font(theme.ty.ui_medium).color(ink).wrap())
            .on_press(move |nesso: &mut Nesso| {
                select(nesso, id.clone());
            });
        Some(row.build(theme).key(end).px(10.0))
    });
    let rows = col().role("list").label("Concepts").children(rows);
    let invert = icon_button(&icons::ARROW_UP_DOWN, "Invert").on_press(invert);
    let concepts = row()
        .w_full()
        .gap(4.0)
        .center_y()
        .child(rows.grow(1.0).shrink().min_w(0.0))
        .child(invert.build(theme));
    vec![kind, field(theme, "Concepts", concepts)]
}

/// Changes each of the selected relations.
fn update(nesso: &mut Nesso, fields: impl Fn(&Record) -> Json) {
    let relations = nesso.details.selected_relations();
    let commands = relations.map(|relation| {
        let mut fields = fields(relation);
        fields["id"] = json!(*relation.id);
        ("relation.update", fields)
    });
    run_each(nesso, commands.collect());
}

fn ends(relation: &Record) -> [Option<&str>; 2] {
    ["source", "target"].map(|end| relation.reference(end).map(|id| &**id))
}
