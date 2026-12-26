//! What is selected, and the panel on the right with its details.

use crate::{
    center, clipboard,
    connections::{self, Connections},
    explorer::{self, name},
    filter_panel,
    messages::{self, Question},
    plugins, search,
    window::{Nesso, panel_button, shortcut},
};
use nesso_core::{Computer, Document, Id, Record, Visit};
use nesso_host::{Caller, name_limit, ordered, records};
use nesso_ui::components::context_menu::{MenuItem, context_menu, menu_button};
use nesso_ui::components::list_row::ListRow;
use nesso_ui::components::note_editor::{Note, OriginalTexts, TextArea, note_editor};
use nesso_ui::components::panel_header::{back, title, window_header};
use nesso_ui::components::split_view::{PaneState, pane};
use nesso_ui::components::text_field::{TextInput, characters_left_beside, field, text_field};
use nesso_ui::{ScrollBar, Theme, icons, language, plural, t};
use rune::{El, Key, PointerPress, ScrollSpec, TextEdit, Tx, col, el, icon, text};
use serde_json::{Map, Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    sync::Arc,
};

pub const NAME: &str = "details-name";
pub const NAME_ON_VIEW: &str = "view-name";
pub const MENU: &str = "details-more";

pub struct Details {
    pub pane: PaneState,
    /// The ids of concepts of the open project and of relations between two of them, or of any if
    /// none is open. Without any, the panel is about the project.
    pub selected: Vec<String>,
    pub menu: Option<PointerPress>,
    /// What the panel shows: the records selected, or the project.
    subjects: Vec<Arc<Record>>,
    name: TextEdit,
    /// Whether the name is being written in the view, over the concept, instead of in the panel.
    on_view: bool,
    note: Note,
    /// All that is written in a field from entering it to leaving it is one undo step.
    visit: Visit,
    /// Those of the open project, or all without one, by name.
    pub concepts: Vec<Arc<Record>>,
    /// Those of the selected records, with how many of them each has. A relation is where both its
    /// concepts are.
    pub projects: Vec<(Arc<Record>, usize)>,
    pub connections: Connections,
    /// The ids of the sections of plugins that are closed.
    pub closed: BTreeSet<String>,
}

impl Details {
    pub fn editors(&self) -> [&TextEdit; 2] {
        [&self.name, &self.note.edit]
    }

    pub fn new() -> Self {
        Self {
            pane: pane(320.0),
            selected: Vec::new(),
            menu: None,
            subjects: Vec::new(),
            name: TextEdit::default(),
            on_view: false,
            note: Note::default(),
            visit: Visit::default(),
            concepts: Vec::new(),
            projects: Vec::new(),
            connections: Connections::default(),
            closed: BTreeSet::new(),
        }
    }

    pub fn show(&mut self, document: &Document, open: Option<&str>) {
        self.concepts = match open {
            Some(_) => linked(document, "project", open, "concept"),
            None => ordered(document, "concept"),
        };
        let here: BTreeSet<&Id> = self.concepts.iter().map(|concept| &concept.id).collect();
        let mut seen = BTreeSet::new();
        self.selected.retain(|id| {
            let record = document.get(id);
            let there = record.is_some_and(|record| match &*record.type_name {
                "concept" => here.contains(&record.id),
                "relation" => ends(record).all(|id| here.contains(id)),
                _ => false,
            });
            there && seen.insert(id.clone())
        });
        let selected = self.selected.iter().filter_map(|id| document.get(id));
        let mut subjects: Vec<_> = selected.cloned().collect();
        let mut projects = BTreeMap::<Id, usize>::new();
        // The panel doesn't show those of several relations.
        let shown = subjects.len() == 1 || subjects.iter().all(|record| is_concept(record));
        for record in subjects.iter().filter(|_| shown) {
            let concept = is_concept(record).then_some(&record.id);
            let places = concept.into_iter().chain(ends(record));
            let places = places.map(|id| linked_ids(document, "concept", id, "project"));
            for project in places.reduce(|a, b| &a & &b).unwrap_or_default() {
                *projects.entry(project).or_default() += 1;
            }
        }
        let every = ordered(document, "project").into_iter();
        let count = |project: Arc<Record>| Some((project.clone(), *projects.get(&project.id)?));
        self.projects = every.filter_map(count).collect();
        if subjects.is_empty() {
            subjects.extend(open.and_then(|id| document.get(id)).cloned());
        }
        let same = {
            let [before, now] = [&self.subjects, &subjects].map(|all| all.iter().map(|it| &it.id));
            before.eq(now)
        };
        self.subjects = subjects;
        self.on_view &= same;
        self.connections
            .show(document, &self.subjects, &here, !same);
        let subject = self.subject().cloned();
        if !same {
            self.note = Note::default();
        }
        let originals = subject
            .as_ref()
            .and_then(|it| original_texts(it, document.computer()));
        self.note.set_originals(originals);
        for (field, edit) in [("name", &mut self.name), ("note", &mut self.note.edit)] {
            let text = subject.as_ref().and_then(|record| record.text(field));
            let text = text.unwrap_or_default();
            // While it is the same, a field keeps its cursor and its own undo.
            if !same || edit.text != text {
                *edit = TextEdit::new(text);
            }
        }
    }

    /// The only record the panel is about, whose texts are in the fields.
    fn subject(&self) -> Option<&Arc<Record>> {
        match &self.subjects[..] {
            [subject] => Some(subject),
            _ => None,
        }
    }

    /// The most characters the name in the field can have.
    pub fn name_limit(&self) -> usize {
        self.subject()
            .map_or(usize::MAX, |record| name_limit(&record.type_name))
    }

    /// The selected concept, if there is nothing else.
    pub fn concept(&self) -> Option<&Record> {
        self.subject().map(|it| &**it).filter(|it| is_concept(it))
    }

    /// Those of this type among what the panel is about.
    pub fn of_type(&self, type_name: &str) -> impl Iterator<Item = &Arc<Record>> {
        let subjects = self.subjects.iter();
        subjects.filter(move |record| *record.type_name == *type_name)
    }

    pub fn selected_concepts(&self) -> impl Iterator<Item = &Arc<Record>> {
        self.of_type("concept")
    }

    pub fn selected_relations(&self) -> impl Iterator<Item = &Arc<Record>> {
        self.of_type("relation")
    }

    /// What is selected, like "2 concepts and 1 relation".
    pub fn count(&self) -> String {
        let mut counts = Vec::new();
        let (concepts, relations) = (self.selected_concepts(), self.selected_relations());
        let (concepts, relations) = (concepts.count(), relations.count());
        if concepts > 0 {
            counts.push(plural!("count.concepts", concepts));
        }
        if relations > 0 {
            counts.push(plural!("count.relations", relations));
        }
        language::list(&counts)
    }
}

fn original_texts(record: &Record, computer: &Computer) -> Option<OriginalTexts> {
    if record.originals.is_empty() {
        return None;
    }
    let mut here = None;
    let mut elsewhere = Vec::new();
    let mut others = BTreeSet::new();
    for (mark, text) in record.originals.iter().rev() {
        if &mark.computer == computer {
            here.get_or_insert_with(|| text.clone().unwrap_or_default());
        } else {
            others.insert(&mark.computer);
            elsewhere.push(text.clone().unwrap_or_default());
        }
    }
    Some(OriginalTexts {
        here,
        elsewhere,
        several: others.len() > 1,
    })
}

fn is_concept(record: &Record) -> bool {
    *record.type_name == *"concept"
}

/// The concepts of a relation.
pub fn ends(record: &Record) -> impl Iterator<Item = &Id> {
    let ends = ["source", "target"].into_iter();
    ends.filter_map(|end| record.reference(end))
}

/// The records at the other end of the memberships of this one.
pub fn linked(document: &Document, end: &str, id: Option<&str>, other: &str) -> Vec<Arc<Record>> {
    let Some(id) = id else { return Vec::new() };
    let ids = linked_ids(document, end, id, other);
    let mut records = ordered(document, other);
    records.retain(|record| ids.contains(&record.id));
    records
}

fn linked_ids(document: &Document, end: &str, id: &str, other: &str) -> BTreeSet<Id> {
    let memberships = records(document, "membership", Some((end, id)));
    let others = memberships.iter().filter_map(|m| m.reference(other));
    others.cloned().collect()
}

/// Saves the name and the note being written, if they changed. False if they couldn't be saved:
/// they stay in their fields, so nothing else may replace them.
pub fn finish_edit(nesso: &mut Nesso) -> bool {
    // An accent or a word still being composed isn't in the text yet.
    nesso.details.name.finish_composition();
    nesso.details.note.edit.finish_composition();
    save(nesso)
}

/// Shows what someone else changed. What the person wrote and isn't saved yet stays in its field.
pub fn show_changes(nesso: &mut Nesso) {
    let details = &nesso.details;
    let before = details.subject().cloned();
    let unsaved = |field, edit: &TextEdit| {
        let saved = before.as_ref()?.text(field).unwrap_or_default();
        (edit.text != saved).then(|| edit.clone())
    };
    let (name, note) = (
        unsaved("name", &details.name),
        unsaved("note", &details.note.edit),
    );
    nesso.show();
    let details = &mut nesso.details;
    if before.map(|it| it.id.clone()) == details.subject().map(|it| it.id.clone()) {
        for (field, edit) in [(&mut details.name, name), (&mut details.note.edit, note)] {
            if let Some(edit) = edit {
                *field = edit;
            }
        }
    }
}

fn save(nesso: &mut Nesso) -> bool {
    let details = &nesso.details;
    let Some(subject) = details.subject().cloned() else {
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

fn accept_note(nesso: &mut Nesso, tx: &mut Tx) {
    let Some(subject) = nesso.details.subject().cloned() else {
        return;
    };
    let command = format!("{}.accept-note", subject.type_name);
    let done = nesso.change(|storage, person| {
        storage.transaction(&command, person, |change| {
            // Storage can finish receiving a file before running the command. Don't clear new
            // originals that weren't there when the person pressed Done.
            if subject.originals.is_empty()
                || !change
                    .document()
                    .get(&subject.id)
                    .is_some_and(|now| now.originals == subject.originals)
            {
                return Ok(Json::Bool(false));
            }
            change.run(&command, json!({ "id": *subject.id }))?;
            Ok(Json::Bool(true))
        })
    });
    if done == Some(Json::Bool(true)) {
        messages::say(nesso, t!("notice.note-checked").into(), true, tx);
    }
}

/// Opens a project and selects some of its concepts and relations, or none.
pub fn go(nesso: &mut Nesso, project: Option<String>, selected: impl IntoIterator<Item = String>) {
    if finish_edit(nesso) {
        nesso.explorer.open = project;
        nesso.details.selected = selected.into_iter().collect();
        nesso.show_details();
    }
}

/// Selects concepts and relations of the open project, or nothing. Any other id is ignored.
pub fn select(nesso: &mut Nesso, records: impl IntoIterator<Item = String>) {
    go(nesso, nesso.explorer.open.clone(), records);
}

/// Selects them with the others, or no longer if they all are already.
pub fn toggle(nesso: &mut Nesso, ids: impl IntoIterator<Item = String>) {
    let mut selected = nesso.details.selected.clone();
    let mut ids: BTreeSet<_> = ids.into_iter().collect();
    if ids.iter().all(|id| selected.contains(id)) {
        selected.retain(|id| !ids.contains(id));
    } else {
        ids.retain(|id| !selected.contains(id));
        selected.extend(ids);
    }
    select(nesso, selected);
}

/// Selects those of these ids that are concepts, and the relations between them.
pub fn select_with_relations(nesso: &mut Nesso, ids: Vec<String>) {
    let Some(document) = nesso.document() else {
        return;
    };
    let concepts = &nesso.details.concepts;
    let ids: BTreeSet<_> = ids.into_iter().collect();
    let concepts = concepts.iter().filter(|concept| ids.contains(&*concept.id));
    let relations = records(document, "relation", None);
    let between = |it: &&Arc<Record>| ends(it).all(|id| ids.contains(&**id));
    let records = concepts.chain(relations.iter().filter(between));
    let records: Vec<_> = records.map(|record| record.id.to_string()).collect();
    select(nesso, records);
}

pub fn select_all(nesso: &mut Nesso) {
    let hidden = match nesso.explorer.open {
        Some(_) => BTreeSet::new(),
        None => nesso.graph.hidden(&nesso.details.selected),
    };
    let concepts = nesso.details.concepts.iter();
    let concepts = concepts.filter(|concept| !hidden.contains(&*concept.id));
    let concepts = concepts.map(|concept| concept.id.to_string());
    select_with_relations(nesso, concepts.collect());
}

/// Runs these commands as one undo step with the name of the last. False if they were refused.
pub fn run_each(nesso: &mut Nesso, commands: Vec<(&str, Json)>) -> bool {
    let Some((name, _)) = commands.last() else {
        return true;
    };
    let name = (*name).to_owned();
    let done = nesso.change(|storage, person| {
        storage.transaction(&name, person, |transaction| {
            for (command, params) in commands {
                transaction.run(command, params)?;
            }
            Ok(Json::Null)
        })
    });
    done.is_some()
}

/// Deletes these projects and the selected relations, and runs this command on the selected
/// concepts.
fn clear(nesso: &mut Nesso, projects: Vec<Id>, command: &str, params: impl Fn(&Id) -> Json) {
    let projects = projects.iter();
    let projects = projects.map(|id| ("project.delete", json!({ "id": **id })));
    let details = &nesso.details;
    let relations = details.selected_relations();
    let relations = relations.map(|it| ("relation.delete", json!({ "id": *it.id })));
    let concepts = details.selected_concepts();
    let concepts = concepts.map(|it| (command, params(&it.id)));
    // First, because deleting a concept deletes its relations.
    run_each(nesso, projects.chain(relations).chain(concepts).collect());
}

fn remove(nesso: &mut Nesso, delete_orphans: bool) {
    let project = json!(nesso.explorer.open);
    let params =
        |id: &Id| json!({ "project": project, "concept": **id, "delete-orphans": delete_orphans });
    clear(nesso, Vec::new(), "project.remove-concept", params);
}

/// Deletes what is selected, and these projects.
pub fn delete(nesso: &mut Nesso, projects: Vec<Id>) {
    clear(
        nesso,
        projects,
        "concept.delete",
        |id| json!({ "id": **id }),
    );
}

/// Asks first if some of the concepts are in several projects, or are all a project has.
pub fn ask_to_delete(nesso: &mut Nesso) {
    let Some(document) = nesso.document() else {
        return;
    };
    let concepts: BTreeSet<_> = nesso.details.selected_concepts().map(|it| &it.id).collect();
    let projects = concepts.iter();
    let projects = projects.map(|id| linked_ids(document, "concept", id, "project"));
    let projects: Vec<_> = projects.collect();
    let shared = projects
        .iter()
        .filter(|projects| projects.len() > 1)
        .count();
    let projects: BTreeSet<_> = projects.into_iter().flatten().collect();
    let is_emptied = |project: &Id| {
        let all = linked_ids(document, "project", project, "concept");
        all.iter().all(|id| concepts.contains(id))
    };
    let emptied: Vec<_> = projects.into_iter().filter(is_emptied).collect();
    if shared == 0 && emptied.is_empty() {
        delete(nesso, emptied);
    } else {
        nesso.question = Some(Question::DeleteSelected {
            shared,
            emptied,
            also: false,
        });
    }
}

/// A key that no control took.
pub fn on_key(nesso: &mut Nesso, key: &Key, tx: &mut Tx) -> bool {
    match key {
        _ if nesso.details.selected.is_empty() => return false,
        Key::Escape => select(nesso, None),
        Key::Enter if nesso.details.concept().is_some() => rename(nesso, tx),
        // On the graph the key would delete concepts of any project.
        Key::Delete | Key::Backspace if nesso.explorer.open.is_some() => remove(nesso, true),
        _ => return false,
    }
    true
}

/// Hides and shows the panel.
pub fn panel_toggle(nesso: &Nesso, theme: &'static Theme) -> El {
    let label = if nesso.details.pane.is_open() {
        t!("details.hide")
    } else {
        t!("details.show")
    };
    panel_button(theme, &icons::PANEL_RIGHT, label, |nesso| {
        &mut nesso.details.pane
    })
}

/// Puts the cursor in one of its fields, showing it if it is hidden.
pub fn write_in(nesso: &mut Nesso, field: &str, tx: &mut Tx) {
    nesso.details.pane.set_open(true);
    tx.focus_when_shown(field, false);
}

/// Puts the cursor in the name of the selected concept, if there is nothing else: where the view
/// shows it, or in the panel.
pub fn rename(nesso: &mut Nesso, tx: &mut Tx) {
    if nesso.details.concept().is_none() {
        return;
    }
    let name = &mut nesso.details.name;
    name.set_selection(0, name.text.len());
    if center::shown(nesso).is_none() {
        return write_in(nesso, NAME, tx);
    }
    nesso.details.on_view = true;
    tx.focus_when_shown(NAME_ON_VIEW, false);
}

pub fn rename_in_panel(nesso: &mut Nesso, tx: &mut Tx) {
    if mem::take(&mut nesso.details.on_view) {
        write_in(nesso, NAME, tx);
    }
}

/// While it is being written there: the concept, its name as it is now, and the field.
pub fn name_on_view(nesso: &Nesso) -> Option<(&Id, &str, TextInput)> {
    let details = &nesso.details;
    let concept = details.concept().filter(|_| details.on_view)?;
    let name = match &*details.name.text {
        "" => t!("untitled"),
        name => name,
    };
    let field = name_input(details, &details.name).label(t!("name"));
    Some((&concept.id, name, field))
}

fn name_input(details: &Details, edit: &TextEdit) -> TextInput {
    TextInput::new(edit)
        .max_len(details.name_limit())
        .placeholder(t!("untitled"))
        .on_edit(|nesso: &mut Nesso| &mut nesso.details.name)
        .on_key(|nesso: &mut Nesso, key, _| {
            if key.key == Key::Escape {
                // Leaving the field then finds the name as it was.
                nesso.details.name.text.clear();
            }
            false
        })
        .on_submit(|_: &mut Nesso, tx| tx.blur())
        // Also for another window.
        .on_blur(|nesso: &mut Nesso, _| {
            finish_edit(nesso);
        })
        .on_focus_change(visit)
}

/// Not called for another window, which isn't leaving the field.
fn visit(nesso: &mut Nesso, entered: bool, _: &mut Tx) {
    if nesso.details.on_view && !entered {
        // One that can't be saved stays in its field.
        nesso.details.on_view = !finish_edit(nesso);
    }
    nesso.details.visit = Visit::default();
    if entered {
        // Its field doesn't notice if it is scrolled out of view.
        explorer::finish_rename(nesso);
    }
}

/// Nothing if there is nothing to be about, and empty while it is hidden.
pub fn view(nesso: &Nesso, theme: &'static Theme, end: f32, overlays: &mut Vec<El>) -> Option<El> {
    let details = &nesso.details;
    if details.subjects.is_empty() && details.concepts.is_empty() {
        return None;
    }
    if !details.pane.is_open() {
        return Some(el());
    }
    if details.subjects.is_empty() {
        return Some(filter_panel::view(nesso, theme, end));
    }
    let has_relations = details.selected_relations().next().is_some();
    let several = details.subject().is_none();
    let (heading, more) = if !details.selected.is_empty() {
        let project = crate::explorer::title(nesso);
        let more = menu(nesso, theme, overlays);
        let heading = match nesso.explorer.open {
            Some(_) => back(theme, project, |nesso: &mut Nesso| select(nesso, None)),
            None if several => title(theme, t!("details.selection")),
            None if has_relations => title(theme, t!("relation")),
            None => title(theme, t!("concept")),
        };
        (heading, Some(more))
    } else {
        (title(theme, t!("project")), None)
    };
    let actions = more.into_iter().chain([panel_toggle(nesso, theme)]);
    let mut sections = Vec::new();
    if several && has_relations {
        let count = text(details.count()).font(theme.ty.ui);
        sections.push(count.color(theme.c.text_muted).wrap());
    } else if several {
        sections.push(names(details, theme));
    } else if !has_relations {
        sections = texts(details, theme);
    }
    sections.extend(connections::relations(nesso, theme, overlays));
    sections.extend(connections::view(nesso, theme));
    if !(details.selected.is_empty() || several && has_relations) {
        sections.push(projects(nesso, theme).key("projects"));
    }
    sections.extend(plugins::sections(nesso, theme));
    let content = col()
        // Another record starts from the top, with fields of its own.
        .key(details.subject().map_or("several", |record| &record.id))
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
        .child(window_header(theme, (0.0, end), heading, actions))
        .child(content);
    Some(panel)
}

/// The fields of a concept or a project.
fn texts(details: &Details, theme: &'static Theme) -> Vec<El> {
    // Two fields of one text would both have its cursor.
    let copy = details.on_view.then(|| TextEdit::new(&*details.name.text));
    let name = copy.as_ref().unwrap_or(&details.name);
    let left = characters_left_beside(theme, name, details.name_limit());
    let note = TextArea::new(&details.note.edit)
        .placeholder(match details.concept() {
            Some(_) => t!("details.concept-note"),
            None => t!("details.project-note"),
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
        text_field(theme, t!("name"), name_input(details, name))
            .key(NAME)
            .children(left),
        note_editor(
            theme,
            t!("note"),
            &details.note,
            note,
            |nesso: &mut Nesso| &mut nesso.details.note,
            changed,
            accept_note,
        ),
    ]
}

/// Of the selected concepts, when there are several, in their usual order.
fn names(details: &Details, theme: &'static Theme) -> El {
    let ids: BTreeSet<_> = details.selected.iter().map(String::as_str).collect();
    let concepts = details.concepts.iter();
    let rows = concepts.filter(|it| ids.contains(&*it.id)).map(|concept| {
        let id = concept.id.to_string();
        ListRow::new(name(concept))
            .key(&*id)
            .on_press(move |nesso: &mut Nesso| select(nesso, Some(id.clone())))
            .build(theme)
    });
    list(theme, &details.count(), rows)
}

fn projects(nesso: &Nesso, theme: &'static Theme) -> El {
    let selected = nesso.details.selected.len();
    let rows = nesso.details.projects.iter().map(|(project, count)| {
        let id = project.id.to_string();
        let mut row = ListRow::new(name(project));
        if selected > 1 {
            let count = t!("details.some-of", some = count, all = selected);
            let shown = name(project).to_owned();
            let detail = text(count.clone()).font(theme.ty.small);
            row = ListRow::new(format!("{shown}, {count}"))
                .title_with(move |font, ink| text(shown).font(font).color(ink).truncate())
                .trailing_accessory(detail.color(theme.c.text_muted));
        }
        row.key(&*id)
            .selected(nesso.explorer.open.as_ref() == Some(&id))
            .on_press(move |nesso: &mut Nesso| {
                go(nesso, Some(id.clone()), nesso.details.selected.clone());
            })
            .build(theme)
    });
    let add = ListRow::new(t!("add-to-project"))
        .key(search::ADD)
        .leading(icon(&icons::PLUS, 16.0).color(theme.c.icon_muted))
        .on_press(search::add_to_project);
    let add = nesso.details.concept().map(|_| add.build(theme));
    list(theme, t!("projects"), rows.chain(add))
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
    let mut menu = context_menu("details-menu", nesso.details.menu, MENU);
    let details = &nesso.details;
    let last = match details.subject() {
        Some(record) if is_concept(record) => t!("details.delete-concept").into(),
        Some(_) => t!("details.delete-relation").into(),
        None => {
            // With concepts, their relations go too without saying.
            let what = match details.selected_concepts().count() {
                0 => details.count(),
                concepts => plural!("count.concepts", concepts),
            };
            t!("details.delete-several", what = what)
        }
    };
    let in_project = nesso.explorer.open.is_some();
    if in_project && details.concept().is_some() {
        let connect = item(&icons::ARROW_RIGHT, t!("connect-to"), search::connect_to);
        menu = menu.item(connect.shortcut(shortcut('L')));
    }
    let hold = |icon, label: &str, key, act: fn(&mut Nesso, &mut Tx) -> bool| {
        let item = MenuItem::new(label).icon(icon).shortcut(shortcut(key));
        item.on_select_tx(move |nesso: &mut Nesso, tx| {
            nesso.details.menu = None;
            act(nesso, tx);
        })
    };
    if in_project && details.selected_concepts().next().is_some() {
        menu = menu.item(hold(&icons::SCISSORS, t!("cut"), 'X', clipboard::cut));
    }
    menu = menu.item(hold(&icons::COPY, t!("copy"), 'C', clipboard::copy));
    if in_project && details.selected_relations().next().is_none() {
        let leave = |nesso: &mut Nesso| remove(nesso, false);
        menu = menu.item(item(
            &icons::FOLDER_MINUS,
            t!("details.remove-from-project"),
            leave,
        ));
    }
    menu.separator()
        .item(item(&icons::TRASH, &last, ask_to_delete))
        .on_close(|nesso: &mut Nesso| nesso.details.menu = None)
        .build_overlay(theme, overlays);
    menu_button(theme, t!("more"), |nesso: &mut Nesso, at| {
        nesso.details.menu = Some(at)
    })
    .key(MENU)
}
