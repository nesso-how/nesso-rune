//! What is selected, and the panel on the right with its details.

use crate::{
    connections::{self, Connections},
    explorer::{self, name},
    messages::Question,
    search,
    window::{Nesso, shortcut},
};
use nesso_core::{Document, Fields, Id, Record, Value, Visit};
use nesso_host::{Caller, ordered};
use nesso_ui::components::context_menu::{MenuItem, context_menu, menu_button};
use nesso_ui::components::list_row::ListRow;
use nesso_ui::components::note_editor::{Note, TextArea, note_editor};
use nesso_ui::components::panel_header::{back, title, window_header};
use nesso_ui::components::split_view::{PaneState, pane};
use nesso_ui::components::text_field::{TextInput, field, text_field};
use nesso_ui::{ScrollBar, Theme, icons};
use rune::{El, Key, PointerPress, ScrollSpec, TextEdit, Tx, col, icon, text};
use serde_json::{Map, json};
use std::{collections::BTreeSet, sync::Arc};

pub const NAME: &str = "details-name";
pub const MENU: &str = "details-more";

pub struct Details {
    pub pane: PaneState,
    /// The id of a concept of the open project, or of any if none is open; or of a relation between
    /// two concepts of the open project. Without one, the panel is about the project.
    pub selected: Option<String>,
    pub menu: Option<PointerPress>,
    /// What the panel shows, and the fields are about.
    subject: Option<Arc<Record>>,
    name: TextEdit,
    note: Note,
    /// All that is written in a field from entering it to leaving it is one undo step.
    visit: Visit,
    /// Those of the open project, or all without one, by name.
    pub concepts: Vec<Arc<Record>>,
    /// Those the selected concept is in, or both concepts of the selected relation.
    pub projects: Vec<Arc<Record>>,
    pub connections: Connections,
}

impl Details {
    pub fn new() -> Self {
        Self {
            pane: pane(320.0),
            selected: None,
            menu: None,
            subject: None,
            name: TextEdit::default(),
            note: Note::default(),
            visit: Visit::default(),
            concepts: Vec::new(),
            projects: Vec::new(),
            connections: Connections::default(),
        }
    }

    pub fn show(&mut self, document: &Document, open: Option<&str>) {
        self.concepts = match open {
            Some(_) => linked(document, "project", open, "concept"),
            None => ordered(document, "concept"),
        };
        // A relation is where both its concepts are.
        let ends = |record: &Record| match (record.reference("source"), record.reference("target"))
        {
            (Some(source), Some(target)) => vec![source.clone(), target.clone()],
            _ => vec![record.id.clone()],
        };
        let here = |id: &Id| self.concepts.iter().any(|concept| concept.id == *id);
        let selected = self.selected.as_ref().and_then(|id| document.get(id));
        let selected = selected.filter(|record| match open {
            Some(_) => ends(record).iter().all(here),
            None => *record.type_name == *"concept",
        });
        self.selected = selected.map(|record| record.id.to_string());
        let ends = selected.map_or(Vec::new(), |record| ends(record));
        let projects = ends.iter();
        let mut projects = projects.map(|id| linked(document, "concept", Some(id), "project"));
        self.projects = projects.next().unwrap_or_default();
        for others in projects {
            self.projects.retain(|project| others.contains(project));
        }
        let subject = selected.or_else(|| document.get(open?)).cloned();
        let id = |record: &Option<Arc<Record>>| record.as_ref().map(|record| record.id.clone());
        let same = id(&self.subject) == id(&subject);
        self.subject = subject;
        let subject = self.subject.as_deref();
        self.connections
            .show(document, subject, &self.concepts, !same);
        for (field, edit) in [("name", &mut self.name), ("note", &mut self.note.edit)] {
            let text = self.subject.as_ref().and_then(|record| record.text(field));
            let text = text.unwrap_or_default();
            // While it is the same, a field keeps its cursor and its own undo.
            if !same || edit.text != text {
                *edit = TextEdit::new(text);
            }
        }
    }
}

/// The records at the other end of the memberships of this one.
pub fn linked(document: &Document, end: &str, id: Option<&str>, other: &str) -> Vec<Arc<Record>> {
    let Some(id) = id else { return Vec::new() };
    let filter = Fields::from([(end.into(), Value::Ref(id.into()))]);
    let memberships = document.list("membership", &filter);
    let memberships = memberships.expect("the core declares memberships with these fields");
    let ids: BTreeSet<&Id> = memberships
        .iter()
        .filter_map(|m| m.reference(other))
        .collect();
    let mut records = ordered(document, other);
    records.retain(|record| ids.contains(&record.id));
    records
}

/// Saves the name and the note being written, if they changed. False if they couldn't be saved:
/// they stay in their fields, so nothing else may replace them.
pub fn finish_edit(nesso: &mut Nesso) -> bool {
    // An accent or a word still being composed isn't in the text yet.
    nesso.details.name.finish_composition();
    nesso.details.note.edit.finish_composition();
    save(nesso)
}

fn save(nesso: &mut Nesso) -> bool {
    let details = &nesso.details;
    let Some(subject) = details.subject.clone() else {
        return true;
    };
    let mut params = Map::new();
    let name = details.name.text.trim();
    // An imported name can have spaces around it: they alone aren't a change.
    if !name.is_empty() && Some(name) != subject.text("name").map(str::trim) {
        params.insert("name".into(), json!(name));
    }
    if details.note.edit.text != subject.text("note").unwrap_or_default() {
        // Emptied, it is as if it had never been written.
        let note = Some(&details.note.edit.text).filter(|note| !note.is_empty());
        params.insert("note".into(), json!(note));
    }
    if params.is_empty() {
        nesso.show_details();
        return true;
    }
    params.insert("id".into(), json!(*subject.id));
    let command = format!("{}.update", subject.type_name);
    let visit = Some(details.visit.clone());
    let saved = nesso.commit(|storage, person| {
        let person = Caller {
            visit,
            ..person.clone()
        };
        storage.run(&command, params.into(), &person)
    });
    saved.is_some()
}

/// Opens a project and selects one of its concepts, or none.
pub fn go(nesso: &mut Nesso, project: Option<String>, concept: Option<String>) {
    if finish_edit(nesso) {
        nesso.explorer.open = project;
        nesso.details.selected = concept;
        nesso.show_details();
    }
}

/// Selects a concept or a relation of the open project, or nothing.
pub fn select(nesso: &mut Nesso, record: Option<String>) {
    go(nesso, nesso.explorer.open.clone(), record);
}

fn relation(nesso: &Nesso) -> Option<&Record> {
    let subject = nesso.details.subject.as_deref();
    subject.filter(|record| *record.type_name == *"relation")
}

/// Whether a concept of the open project is selected.
pub fn on_map(nesso: &Nesso) -> bool {
    let concept = nesso.details.selected.is_some() && relation(nesso).is_none();
    concept && nesso.explorer.open.is_some()
}

fn remove(nesso: &mut Nesso, delete_orphans: bool) {
    let params = json!({
        "project": nesso.explorer.open,
        "concept": nesso.details.selected,
        "delete-orphans": delete_orphans,
    });
    nesso.run("project.remove-concept", params);
}

/// A key that no control took.
pub fn on_key(nesso: &mut Nesso, key: &Key) -> bool {
    let ours = nesso.details.selected.is_some();
    match key {
        Key::Escape if ours => select(nesso, None),
        Key::Delete | Key::Backspace if relation(nesso).is_some() => delete(nesso),
        Key::Delete | Key::Backspace if on_map(nesso) => remove(nesso, true),
        _ => return false,
    }
    true
}

fn delete(nesso: &mut Nesso) {
    let details = &nesso.details;
    let (Some(id), Some(subject)) = (details.selected.clone(), &details.subject) else {
        return;
    };
    if relation(nesso).is_some() {
        nesso.run("relation.delete", json!({ "id": id }));
    } else if details.projects.len() > 1 {
        nesso.question = Some(Question::DeleteConcept {
            id,
            name: name(subject).into(),
            projects: details.projects.len(),
        });
    } else {
        nesso.run("concept.delete", json!({ "id": id }));
    }
}

pub fn view(nesso: &Nesso, theme: &'static Theme, end: f32, overlays: &mut Vec<El>) -> Option<El> {
    let details = &nesso.details;
    let Some(subject) = &details.subject else {
        return (!nesso.explorer.empty).then(|| hint(theme, end));
    };
    let (heading, more) = if details.selected.is_some() {
        let project = crate::explorer::title(nesso);
        let more = menu(nesso, theme, overlays);
        let heading = match nesso.explorer.open {
            Some(_) => back(theme, project, |nesso: &mut Nesso| select(nesso, None)),
            None => title(theme, "Concept"),
        };
        (heading, Some(more))
    } else {
        (title(theme, "Project"), None)
    };
    let mut sections = match relation(nesso) {
        Some(relation) => connections::relation(nesso, theme, relation, overlays).into(),
        None => texts(details, theme),
    };
    sections.extend(connections::view(nesso, theme));
    if details.selected.is_some() {
        sections.push(projects(nesso, theme));
    }
    let content = col()
        // Another record starts from the top, with fields of its own.
        .key(&*subject.id)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(20.0)
        .gap(24.0)
        .scroll(ScrollSpec::default())
        .children(sections)
        .scroll_bar(theme);
    let panel = col()
        .w_full()
        .h_full()
        .child(window_header(theme, (0.0, end), heading, more))
        .child(content);
    Some(panel)
}

/// What the graph is for, until a concept is selected.
fn hint(theme: &'static Theme, end: f32) -> El {
    let hint = "Click a concept to see its note and what it is connected to. Double-click it to \
                open its project.";
    let hint = text(hint).font(theme.ty.ui).color(theme.c.text_muted);
    col()
        .w_full()
        .h_full()
        .child(window_header(
            theme,
            (0.0, end),
            title(theme, "Graph"),
            None,
        ))
        .child(col().w_full().padding(20.0).child(hint.wrap()))
}

/// The fields of a concept or a project.
fn texts(details: &Details, theme: &'static Theme) -> Vec<El> {
    // Not called for another window, which isn't leaving the field.
    let visit = |nesso: &mut Nesso, entered, _: &mut Tx| {
        nesso.details.visit = Visit::default();
        if entered {
            // Its field doesn't notice if it is scrolled out of view.
            explorer::finish_rename(nesso);
        }
    };
    let name = TextInput::new(&details.name)
        .placeholder("Untitled")
        .on_edit(|nesso: &mut Nesso| &mut nesso.details.name)
        .on_key(|nesso: &mut Nesso, key, _| {
            if key.key == Key::Escape {
                // Leaving the field then finds the name as it was.
                nesso.details.name.text.clear();
            }
            false
        })
        .on_submit(|_: &mut Nesso, tx| tx.blur())
        .on_blur(|nesso: &mut Nesso, _| {
            finish_edit(nesso);
        })
        .on_focus_change(visit);
    let note = TextArea::new(&details.note.edit)
        .placeholder(match details.selected {
            Some(_) => "Write it in your own words",
            None => "What are you studying, and why?",
        })
        .on_focus_change(visit);
    let changed = |nesso: &mut Nesso| {
        if !nesso.details.note.edit.focused {
            // A box ticked without entering the note is undone alone.
            nesso.details.visit = Visit::default();
        }
        save(nesso);
    };
    vec![
        text_field(theme, "Name", name).key(NAME),
        note_editor(
            theme,
            "Note",
            &details.note.edit,
            note,
            |nesso: &mut Nesso| &mut nesso.details.note,
            changed,
        ),
    ]
}

fn projects(nesso: &Nesso, theme: &'static Theme) -> El {
    let rows = nesso.details.projects.iter().map(|project| {
        let id = project.id.to_string();
        ListRow::new(name(project))
            .key(&*id)
            .selected(nesso.explorer.open.as_ref() == Some(&id))
            .on_press(move |nesso: &mut Nesso| {
                go(nesso, Some(id.clone()), nesso.details.selected.clone());
            })
            .build(theme)
    });
    let add = ListRow::new("Add to project")
        .key(search::ADD)
        .leading(icon(&icons::PLUS, 16.0).color(theme.c.icon_muted))
        .on_press(search::add_to_project);
    let add = relation(nesso).is_none().then(|| add.build(theme));
    list(theme, "Projects", rows.chain(add))
}

/// Rows under a label.
pub fn list(theme: &Theme, label: &str, rows: impl IntoIterator<Item = El>) -> El {
    let list = col().role("list").label(label).w_full().gap(2.0);
    field(theme, label, list.children(rows))
}

/// The button of the menu, and the menu when it is open.
fn menu(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let item = |icon, label: &str, act: fn(&mut Nesso)| {
        let item = MenuItem::new(label).icon(icon);
        item.on_select(move |nesso: &mut Nesso| {
            nesso.details.menu = None;
            act(nesso);
        })
    };
    let leave = |nesso: &mut Nesso| remove(nesso, false);
    let mut menu = context_menu("details-menu", nesso.details.menu, MENU);
    let last = if relation(nesso).is_some() {
        "Delete relation"
    } else {
        "Delete concept"
    };
    if on_map(nesso) {
        let connect = item(&icons::ARROW_RIGHT, "Connect to…", search::connect_to);
        let leave = item(&icons::FOLDER_MINUS, "Remove from project", leave);
        let connect = connect.shortcut(shortcut('L'));
        menu = menu.item(connect).item(leave).separator();
    }
    menu.item(item(&icons::TRASH, last, delete))
        .on_close(|nesso: &mut Nesso| nesso.details.menu = None)
        .build_overlay(theme, overlays);
    menu_button(theme, |nesso: &mut Nesso, at| nesso.details.menu = Some(at)).key(MENU)
}
