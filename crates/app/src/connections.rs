//! The connections of the selected concept, and the details of a relation.

use crate::{
    details::{ends, list, run_each, select, write_in},
    explorer::name,
    window::Nesso,
};
use nesso_core::{Document, Id, Record};
use nesso_host::{name_limit, records, suggested};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::choice::{Choice, ComboboxState, choice};
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::list_row::{ControlSize, ListRow};
use nesso_ui::components::text_field::field;
use nesso_ui::{Theme, icons, language, t};
use rune::{El, Tx, col, row, text};
use serde_json::{Value as Json, json};
use std::{collections::BTreeSet, sync::Arc};

/// The field with the type of the selected relation.
pub const TYPE: &str = "relation-type";

#[derive(Default)]
pub struct Connections {
    /// Those of the selected concept: first the ones the open project shows, then by name.
    all: Vec<Connection>,
    /// The type of the selected relations, or nothing. None if they have several, or if there is
    /// anything else.
    kind: Option<String>,
    /// The names of the types in use.
    kinds: Vec<String>,
    /// Those of the ready-made types to suggest.
    suggested: Vec<&'static str>,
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
    /// `here` are the concepts of the open project, and `changed` is whether the subjects are
    /// others.
    pub fn show(
        &mut self,
        document: &Document,
        subjects: &[Arc<Record>],
        here: &BTreeSet<&Id>,
        changed: bool,
    ) {
        if changed {
            self.choice = ComboboxState::default();
        }
        let every = records(document, "relation", None);
        let mut used: BTreeSet<_> = every.iter().map(|each| kind(document, each)).collect();
        used.remove("");
        self.suggested = suggested(&used, language::current()).collect();
        self.kinds = used.into_iter().collect();
        let first = subjects.first();
        let same = |record: &Arc<Record>| {
            let kind = first.and_then(|first| first.reference("type"));
            *record.type_name == *"relation" && record.reference("type") == kind
        };
        let first = first.filter(|_| subjects.iter().all(same));
        self.kind = first.map(|relation| kind(document, relation));
        self.all.clear();
        for (end, far) in [("source", "target"), ("target", "source")] {
            // Nothing ends at a project or at a relation, so they have none.
            let [subject] = subjects else { break };
            for relation in records(document, "relation", Some((end, &subject.id))) {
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
        write_in(nesso, TYPE, tx);
    }
}

/// The name of its type, if it has one.
pub fn kind(document: &Document, relation: &Record) -> String {
    let found = relation.reference("type").and_then(|id| document.get(id));
    let name = found.and_then(|found| found.text("name"));
    name.unwrap_or_default().trim().to_owned()
}

/// A list for each direction that has connections.
pub fn view(nesso: &Nesso, theme: &'static Theme) -> impl Iterator<Item = El> {
    let lists = [
        (t!("connections.to"), true),
        (t!("connections.from"), false),
    ];
    lists.into_iter().filter_map(move |(label, leaves)| {
        let all = nesso.details.connections.all.iter();
        let mut those = all.filter(|c| c.leaves == leaves).peekable();
        those.peek()?;
        Some(list(theme, label, those.map(|c| connection_row(theme, c))))
    })
}

/// It opens the other concept.
fn connection_row(theme: &'static Theme, connection: &Connection) -> El {
    let muted = theme.c.text_muted;
    let ink = if connection.here {
        theme.c.text_base
    } else {
        muted
    };
    let words = [name(&connection.other), &connection.kind];
    let words = words.into_iter().filter(|word| !word.is_empty());
    let label = words.clone().collect::<Vec<_>>().join(", ");
    let words = words.zip([ink, muted]).map(|(word, ink)| {
        let word = text(word.to_owned()).font(theme.ty.ui).color(ink);
        word.wrap().max_w_full()
    });
    // The type goes under the name if it doesn't fit beside it.
    let title = row().w_full().flex_wrap().justify_between();
    let title = title.gaps(0.0, 12.0).children(words);
    let row = ListRow::new(label)
        .key(&*connection.relation)
        .control_size(ControlSize::Small)
        .title_with(|_, _| title);
    if !connection.here {
        return row.build(theme).px(10.0).help(t!("not-in-this-project"));
    }
    let id = connection.other.id.to_string();
    row.on_press(move |nesso: &mut Nesso| {
        select(nesso, Some(id.clone()));
    })
    .build(theme)
    .px(10.0)
}

/// The type of the selected relations, if they have the same, and what they connect.
pub fn relations(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) -> Vec<El> {
    let connections = &nesso.details.connections;
    let Some(value) = &connections.kind else {
        return Vec::new();
    };
    let kind = Choice {
        key: TYPE,
        label: t!("relation.type"),
        value,
        names: &connections.kinds,
        suggested: &connections.suggested,
        create: |name| t!("create-name", name = name),
        clear: t!("relation.clear-type"),
        limit: name_limit("relation"),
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
            let end = |end| relation.reference(end).map(|id| &**id);
            json!({ "source": end("target"), "target": end("source") })
        });
    };
    let mut selected = nesso.details.selected_relations();
    let (Some(relation), None) = (selected.next(), selected.next()) else {
        let button = Button::new(t!("relation.invert")).variant(ButtonVariant::Outline);
        return vec![kind, button.on_press(invert).build(theme)];
    };
    let rows = [true, false].into_iter().zip(ends(relation));
    let rows = rows.filter_map(|(is_source, id)| {
        let mut concepts = nesso.details.concepts.iter();
        let concept = name(concepts.find(|concept| concept.id == *id)?);
        let (shown, id) = (concept.to_owned(), id.to_string());
        let (end, label) = if is_source {
            (
                t!("relation.from"),
                t!("relation.from-concept", name = concept),
            )
        } else {
            (t!("relation.to"), t!("relation.to-concept", name = concept))
        };
        let end_name = text(end)
            .font(theme.ty.ui)
            .color(theme.c.text_muted)
            .w(34.0);
        let row = ListRow::new(label)
            .control_size(ControlSize::Small)
            .leading(end_name)
            .title_with(move |_, ink| text(shown).font(theme.ty.ui_medium).color(ink).wrap())
            .on_press(move |nesso: &mut Nesso| {
                select(nesso, Some(id.clone()));
            });
        Some(row.build(theme).key(end).px(10.0))
    });
    let rows = col().role("list").label(t!("concepts")).children(rows);
    let invert = icon_button(&icons::ARROW_UP_DOWN, t!("relation.invert")).on_press(invert);
    let concepts = row()
        .w_full()
        .gap(4.0)
        .center_y()
        .child(rows.grow(1.0).shrink().min_w(0.0))
        .child(invert.build(theme));
    vec![kind, field(theme, t!("concepts"), concepts)]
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
