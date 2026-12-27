//! The groups and projects on the left, and what a person can do to them.

use crate::{
    details,
    filter::Filter,
    import,
    messages::Question,
    search, settings,
    window::{Nesso, panel_button, shortcut},
};
use nesso_core::{Document, Record, Value};
use nesso_host::{name_limit, ordered, orphans, records};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::context_menu::{MenuEntry, MenuItem, context_menu, menu_button};
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::list_row::ListRow;
use nesso_ui::components::panel_header::{after_button, window_header};
use nesso_ui::components::text_field::characters_left_over;
use nesso_ui::components::tree::{
    self, Drag, DropMark, RowExtras, Tree, TreeItem, TreeModel, TreeRow,
};
use nesso_ui::{Theme, icons, plural, t};
use rune::{
    El, Icon, InputBudget, Key, KeyEvent, PointerPress, TextEdit, Tx, col, el, icon, row, text,
};
use serde_json::json;
use std::{mem, sync::Arc};

pub const KEY: &str = "projects";
/// The key Rune Kit gives to the field of the row being renamed.
const EDITOR: &str = "projects-edit";
/// Rows that aren't records. A record's row has its id, and a pinned project has a second row.
const PINNED: &str = "pinned";
const UNGROUPED: &str = "ungrouped";
const PINNED_ROW: &str = "pinned:";

pub struct Explorer {
    rows: TreeModel<Row>,
    /// The rows closed the last time, until there is a document to show.
    pub remembered: Vec<String>,
    /// The id of the open project.
    pub open: Option<String>,
    pub menu: Option<(String, PointerPress)>,
    pub groups_open: bool,
    /// The row being dragged, and where it would go.
    drag: Option<(String, Option<Place>)>,
    /// How many there are, also in no project.
    concepts: usize,
    /// No projects and no concepts, as at the first launch.
    pub empty: bool,
}

/// Where a group or a project can move, and the row that shows it.
struct Place {
    group: Option<String>,
    /// None to go last.
    before: Option<String>,
    mark: (String, DropMark),
}

struct Row {
    label: String,
    /// The group of a pinned project.
    detail: String,
    /// None for a title, or the line in an empty group.
    record: Option<Arc<Record>>,
}

impl Row {
    fn text(label: &str) -> Self {
        Self {
            label: label.into(),
            detail: String::new(),
            record: None,
        }
    }

    fn of(record: &Arc<Record>) -> Self {
        Self {
            record: Some(record.clone()),
            ..Self::text(name(record))
        }
    }

    fn record(&self, type_name: &str) -> Option<&Record> {
        let record = self.record.as_deref();
        record.filter(|record| *record.type_name == *type_name)
    }
}

impl Explorer {
    pub fn new() -> Self {
        Self {
            rows: TreeModel::new().key(KEY),
            remembered: Vec::new(),
            open: None,
            menu: None,
            groups_open: false,
            drag: None,
            concepts: 0,
            empty: false,
        }
    }

    pub fn show(&mut self, document: &Document) {
        let mut closed = mem::take(&mut self.remembered);
        closed.extend(self.closed().map(str::to_owned));
        let cursor = self.rows.cursor().map(str::to_owned);
        // An agent can change something while the person writes a name.
        let row = self.rows.editing().map(str::to_owned);
        let written = row.zip(self.rows.editor().cloned());
        self.rows.clear();

        let groups = ordered(document, "group");
        let mut projects = ordered(document, "project");
        projects.sort_by_key(|project| {
            let group = project.reference("group");
            let index = groups.iter().position(|record| Some(&record.id) == group);
            index.unwrap_or(groups.len())
        });
        for record in projects.iter().filter(|record| pinned(record)) {
            if !self.rows.contains(PINNED) {
                self.rows
                    .insert_branch(None, PINNED, Row::text(t!("explorer.pinned")));
            }
            let row = Row {
                detail: group_name(document, record).into(),
                ..Row::of(record)
            };
            let id = format!("{PINNED_ROW}{}", record.id);
            self.rows.insert(Some(PINNED), id, row);
        }
        for group in &groups {
            self.rows.insert_branch(None, &*group.id, Row::of(group));
        }
        // A project being dragged can leave its group even if no other is without one.
        let dragged = self.drag.as_ref().and_then(|(id, _)| document.get(id));
        if dragged.is_some_and(|record| *record.type_name == *"project")
            || projects.iter().any(|it| it.reference("group").is_none())
        {
            let title = Row::text(t!("projects"));
            self.rows.insert_branch(None, UNGROUPED, title);
        }
        for record in &projects {
            let group = record.reference("group").map_or(UNGROUPED, |id| id);
            self.rows.insert(Some(group), &*record.id, Row::of(record));
        }
        let roots = self.rows.children(None).map(str::to_owned);
        for id in roots.collect::<Vec<_>>() {
            if !self.rows.has_children(&id) {
                let line = format!("empty:{id}");
                self.rows
                    .insert(Some(&id), &*line, Row::text(t!("no-projects")));
                self.rows.set_disabled(&line, true);
            }
        }

        self.rows.expand_all();
        for id in closed {
            self.rows.set_expanded(&id, false);
        }
        if let Some(cursor) = cursor {
            self.rows.select(&cursor);
        }
        if let Some((row, name)) = written {
            self.keep_rename(&row, name);
        }
        self.open.take_if(|id| document.get(id).is_none());
        self.concepts = records(document, "concept", None).len();
        self.empty = projects.is_empty() && self.concepts == 0;
    }

    /// The groups that don't show their projects, and the titles that work as one.
    pub fn closed(&self) -> impl Iterator<Item = &str> {
        let roots = self.rows.children(None);
        roots.filter(|id| !self.rows.is_expanded(id))
    }

    pub fn rename(&mut self, row: &str, tx: &mut Tx) {
        self.rows.reveal(row, tx);
        if let Some(record) = self.record(row).cloned() {
            self.rows
                .begin_edit(row, record.text("name").unwrap_or_default());
            if let Some(name) = self.rows.editor_mut() {
                name.set_input_budget(Some(InputBudget::chars(name_limit(&record.type_name))));
            }
        }
    }

    pub fn editor(&self) -> Option<&TextEdit> {
        self.rows.editor()
    }

    fn keep_rename(&mut self, row: &str, name: TextEdit) {
        if self.rows.begin_edit(row, "") {
            // Leave focus where it is.
            self.rows.take_edit_focus_request();
            if let Some(editor) = self.rows.editor_mut() {
                *editor = name;
            }
        }
    }

    fn record(&self, row: &str) -> Option<&Arc<Record>> {
        self.rows.get(row)?.record.as_ref()
    }

    /// Every project once, as they are listed.
    pub fn projects(&self) -> impl Iterator<Item = &Arc<Record>> {
        let roots = self.rows.children(None);
        let rows = roots.flat_map(|root| self.rows.children(Some(root)));
        rows.filter_map(|row| {
            let project = self.record(row)?;
            (row.starts_with(PINNED_ROW) || !pinned(project)).then_some(project)
        })
    }

    /// The groups, or the projects in the same place. None for a pinned row, which has no order of
    /// its own.
    fn siblings(&self, row: &str) -> Vec<&str> {
        let siblings = self.rows.children(self.rows.parent(row));
        let siblings = siblings.filter(|id| self.is_movable(id));
        siblings.collect()
    }

    fn is_movable(&self, row: &str) -> bool {
        self.record(row).is_some() && !row.starts_with(PINNED_ROW)
    }

    /// Where `dragged` goes if dropped on this half of a row.
    fn place(&self, dragged: &str, over: &str, lower: bool) -> Option<Place> {
        let next = |row: &str| {
            let mut siblings = self.rows.children(self.rows.parent(row));
            siblings.find(|id| *id == row)?;
            siblings.next()
        };
        let root = self.rows.parent(over).unwrap_or(over);
        if root == PINNED {
            return None;
        }
        let mut group = None;
        let (before, mark) = if self.rows.get(dragged)?.record("group").is_some() {
            let expanded = self.rows.is_expanded(root);
            let after = root != UNGROUPED && (over != root || lower && !expanded);
            match if after { next(root) } else { Some(root) } {
                Some(next) => (Some(next), (next, DropMark::Above)),
                None => {
                    let last = self.rows.children(Some(root)).last();
                    let last = last.filter(|_| expanded).unwrap_or(root);
                    (None, (last, DropMark::Below))
                }
            }
        } else {
            group = (root != UNGROUPED).then(|| root.to_owned());
            match if lower { next(over) } else { Some(over) } {
                _ if !self.is_movable(over) || over == root => (None, (over, DropMark::Into)),
                Some(next) => (Some(next), (next, DropMark::Above)),
                None => (None, (over, DropMark::Below)),
            }
        };
        let before = before.filter(|id| *id != UNGROUPED).map(str::to_owned);
        (before.as_deref() != Some(dragged)).then(|| Place {
            group,
            before,
            mark: (mark.0.to_owned(), mark.1),
        })
    }
}

/// The name to show.
pub fn name(record: &Record) -> &str {
    match record.text("name") {
        None | Some("") => t!("untitled"),
        Some(name) => name,
    }
}

/// The name of the group a project is in, if any.
pub fn group_name<'a>(document: &'a Document, project: &Record) -> &'a str {
    let group = project.reference("group").and_then(|id| document.get(id));
    group.map_or("", |group| name(group))
}

fn pinned(record: &Record) -> bool {
    record.fields.get("pinned") == Some(&Value::Bool(true))
}

/// Creates it without a name, with the cursor where the name goes.
fn create(nesso: &mut Nesso, what: &str, tx: &mut Tx) -> Option<String> {
    let answer = nesso.run(&format!("{what}.create"), json!({ "name": "" }))?;
    let id = answer["id"].as_str()?.to_owned();
    nesso.sidebar.set_open(true);
    nesso.explorer.rename(&id, tx);
    Some(id)
}

fn new_project(nesso: &mut Nesso, tx: &mut Tx) {
    if let Some(id) = create(nesso, "project", tx) {
        details::go(nesso, Some(id), None);
    }
}

/// Puts it before another, or last. `group` is for projects only.
fn move_to(nesso: &mut Nesso, row: &str, group: Option<&str>, before: Option<&str>) {
    let Some(record) = nesso.explorer.record(row) else {
        return;
    };
    let mut params = json!({ "id": &*record.id, "before": before });
    if *record.type_name == *"project" {
        params["group"] = json!(group);
    }
    nesso.run(&format!("{}.move", record.type_name), params);
}

fn on_drag(nesso: &mut Nesso, event: Drag, _: &mut Tx) {
    if matches!(event, Drag::Start(_)) {
        finish_rename(nesso);
    }
    let explorer = &mut nesso.explorer;
    match event {
        Drag::Start(row) => {
            explorer.drag = Some((row.to_owned(), None));
            nesso.show();
        }
        Drag::Over(over) => {
            if let Some((dragged, _)) = &explorer.drag {
                let place = over.and_then(|(row, lower)| explorer.place(dragged, row, lower));
                explorer.drag = Some((dragged.clone(), place));
            }
        }
        Drag::Drop { row, over, lower } => {
            explorer.drag = None;
            if let Some(place) = explorer.place(row, over, lower) {
                let (group, before) = (place.group.as_deref(), place.before.as_deref());
                move_to(nesso, row, group, before);
            }
        }
        Drag::End => {
            explorer.drag = None;
            nesso.show();
        }
    }
}

fn set_name(nesso: &mut Nesso, row: &str, name: &str) -> bool {
    let name = name.trim();
    let record = nesso.explorer.record(row).cloned();
    // As in the panel, spaces around an imported name aren't a change.
    let is_new = |record: &Arc<Record>| record.text("name").map(str::trim) != Some(name);
    if let Some(record) = record.filter(|it| !name.is_empty() && is_new(it)) {
        let command = format!("{}.update", record.type_name);
        let params = json!({ "id": &*record.id, "name": name });
        return nesso
            .commit(|storage, person| storage.run(&command, params, person))
            .is_some();
    }
    true
}

/// Keeps the name being written, or leaves the editor in place if it can't be saved.
pub fn finish_rename(nesso: &mut Nesso) -> bool {
    let rows = &mut nesso.explorer.rows;
    let Some(editor) = rows.editor_mut() else {
        return true;
    };
    editor.finish_composition();
    let editor = editor.clone();
    let Some(row) = rows.cancel_edit() else {
        return true;
    };
    if set_name(nesso, &row, &editor.text) {
        return true;
    }
    nesso.explorer.keep_rename(&row, editor);
    false
}

fn delete(nesso: &mut Nesso, row: &str) {
    let (Some(document), Some(row)) = (nesso.document(), nesso.explorer.rows.get(row)) else {
        return;
    };
    let Some(record) = &row.record else { return };
    let (id, name) = (record.id.to_string(), row.label.clone());
    nesso.question = Some(if row.record("group").is_some() {
        Question::DeleteGroup { id, name }
    } else {
        Question::DeleteProject {
            only_here: orphans(document, &id).len(),
            id,
            name,
            keep: false,
        }
    });
}

/// Hides and shows it.
pub fn toggle(nesso: &Nesso, theme: &'static Theme) -> El {
    let label = if nesso.sidebar.is_open() {
        t!("explorer.hide")
    } else {
        t!("explorer.show")
    };
    panel_button(theme, &icons::PANEL_LEFT, label, |nesso| &mut nesso.sidebar)
}

/// `start` is what the system's buttons take of the first row.
pub fn view(nesso: &Nesso, theme: &'static Theme, start: f32, overlays: &mut Vec<El>) -> El {
    if !nesso.sidebar.is_open() {
        return el();
    }
    menu(nesso, theme, overlays);
    if let Some(name) = nesso.explorer.rows.editor() {
        let limit = name.max_len().unwrap_or(usize::MAX);
        overlays.extend(characters_left_over(theme, EDITOR, &name.text, limit));
    }
    let new_group = |nesso: &mut Nesso, tx: &mut Tx| {
        create(nesso, "group", tx);
    };
    let actions = [
        icon_button(&icons::FOLDER_PLUS, t!("new-group")).on_press(new_group),
        icon_button(&icons::PLUS, t!("new-project")).on_press(new_project),
    ];
    let actions = actions.map(|button| button.build(theme));
    let muted = |detail: String| {
        let detail = text(detail).font(theme.ty.small_medium);
        detail.color(theme.c.text_muted)
    };
    let search = ListRow::new(t!("search"))
        .key(search::KEY)
        .leading(icon(&icons::SEARCH, 16.0).color(theme.c.icon_muted))
        .trailing_accessory(muted(shortcut('K')))
        .on_press(search::open);
    let concepts = nesso.explorer.concepts;
    let label = plural!("count.concepts", concepts);
    let graph = ListRow::new(t!("explorer.graph", concepts = label))
        .title_with(|font, ink| text(t!("graph")).font(font).color(ink))
        .trailing_accessory(muted(concepts.to_string()))
        .leading(icon(&icons::WAYPOINTS, 16.0).color(theme.c.icon_muted))
        .selected(nesso.explorer.open.is_none() && !nesso.explorer.empty)
        .on_press(|nesso: &mut Nesso| details::go(nesso, None, None));
    let top = [search.build(theme), graph.build(theme)];
    let rows = col().w_full().grow(1.0).min_h(0.0).px(8.0).pt(12.0);
    let settings = icon_button(&icons::SETTINGS, t!("settings")).on_press(settings::open);
    let settings = settings.build(theme).key(settings::KEY);
    col()
        .w_full()
        .h_full()
        .fill(theme.c.bg_deep)
        .on_background_press(|_: &mut Nesso, tx: &mut Tx| tx.focus(KEY, false))
        // They would delete the selected concept, which isn't here.
        .on_key(|_: &mut Nesso, key: &KeyEvent, _: &mut Tx| {
            matches!(key.key, Key::Delete | Key::Backspace)
        })
        .child(window_header(
            theme,
            (start, 0.0),
            after_button(toggle(nesso, theme), el()),
            actions,
        ))
        .child(col().w_full().px(8.0).pt(12.0).gap(2.0).children(top))
        .child(rows.child(self::rows(nesso, theme)))
        .child(row().w_full().px(8.0).py(8.0).child(settings))
}

fn rows(nesso: &Nesso, theme: &'static Theme) -> El {
    let muted = theme.c.text_muted;
    let rows = Tree::new(
        |nesso: &Nesso| &nesso.explorer.rows,
        |nesso: &mut Nesso| &mut nesso.explorer.rows,
        |row| &row.label,
    )
    .name(t!("projects"))
    .row(move |item, _| {
        let mut row = TreeItem::new(&item.label);
        if item.record("project").is_none() {
            row = row.label_color(muted);
        }
        if item.detail.is_empty() {
            row
        } else {
            row.badge(&item.detail)
        }
    })
    .open_on_click(true)
    .on_open(|nesso: &mut Nesso, row, _| {
        let project = row.strip_prefix(PINNED_ROW).unwrap_or(row);
        details::go(nesso, Some(project.into()), None);
    })
    .on_rename(|nesso: &mut Nesso, row, name, _| {
        if !set_name(nesso, row, name)
            && let Some(record) = nesso.explorer.record(row)
        {
            let budget = InputBudget::chars(name_limit(&record.type_name));
            let editor = TextEdit::new(name).with_input_budget(budget);
            nesso.explorer.keep_rename(row, editor);
        }
    })
    .on_menu(|nesso: &mut Nesso, row, at, _| open_menu(nesso, row, at))
    .on_drag_payload(|nesso: &Nesso, row| {
        let movable = nesso.explorer.is_movable(row);
        movable.then(|| tree::dragged(row))
    });
    let extras = move |nesso: &Nesso, item: &Row, row: &TreeRow| {
        let id = row.id.to_owned();
        let button = menu_button(theme, t!("more"), move |nesso: &mut Nesso, at| {
            open_menu(nesso, &id, at);
        });
        let menu = nesso.explorer.menu.as_ref();
        let drag = nesso.explorer.drag.as_ref();
        let mark = drag.and_then(|(_, place)| Some(&place.as_ref()?.mark));
        RowExtras {
            current: nesso.explorer.open.as_deref() == Some(row.id),
            position: tree::position(&nesso.explorer.rows, row.id),
            action: item.record.as_ref().map(|_| button),
            action_shown: menu.is_some_and(|(open, _)| open == row.id),
            label: item.label.clone(),
            dragging: drag.is_some(),
            mark: mark.and_then(|(over, mark)| (over == row.id).then_some(*mark)),
        }
    };
    tree::tree(theme, KEY, rows, nesso, extras, on_drag)
}

fn open_menu(nesso: &mut Nesso, row: &str, at: PointerPress) {
    if nesso.explorer.record(row).is_some() {
        nesso.explorer.menu = Some((row.to_owned(), at));
        nesso.explorer.groups_open = false;
    }
}

/// A menu item that acts on this row.
fn item(
    row: &str,
    icon: &'static Icon,
    label: &str,
    act: impl Fn(&mut Nesso, &str, &mut Tx) + 'static,
) -> MenuItem {
    let row = row.to_owned();
    let item = MenuItem::new(label).icon(icon);
    item.on_select_tx(move |nesso: &mut Nesso, tx: &mut Tx| {
        nesso.explorer.menu = None;
        act(nesso, &row, tx);
    })
}

fn menu(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let explorer = &nesso.explorer;
    let at = explorer.menu.as_ref().map(|(_, at)| *at);
    let row = explorer.menu.as_ref().map_or("", |(row, _)| row);
    let mut menu = context_menu("project-menu", at, KEY).item(item(
        row,
        &icons::PENCIL,
        t!("explorer.rename"),
        |nesso, row, tx| nesso.explorer.rename(row, tx),
    ));
    let project = explorer.rows.get(row).and_then(|row| row.record("project"));
    if let Some(project) = project {
        let group = project.reference("group").map(|id| &**id);
        let (id, pin) = (project.id.to_string(), !pinned(project));
        let (icon, label) = if pin {
            (&icons::PIN, t!("explorer.pin"))
        } else {
            (&icons::PIN_OFF, t!("explorer.unpin"))
        };
        menu = menu
            .item(item(row, icon, label, move |nesso, _, _| {
                nesso.run("project.update", json!({ "id": id, "pinned": pin }));
            }))
            .item(item(
                row,
                &icons::WAYPOINTS,
                t!("explorer.show-on-graph"),
                {
                    let id = project.id.clone();
                    move |nesso, _, _| {
                        details::go(nesso, None, None);
                        nesso.graph.show_only(Filter::only(id.clone()));
                    }
                },
            ))
            .item(
                MenuItem::new(t!("explorer.move-to-group"))
                    .icon(&icons::FOLDER_INPUT)
                    .submenu(groups(explorer, row, group), explorer.groups_open)
                    .on_submenu(|nesso: &mut Nesso, open| nesso.explorer.groups_open = open),
            );
        if group.is_some() {
            let leave = |nesso: &mut Nesso, row: &str, _: &mut Tx| {
                move_to(nesso, row, None, None);
            };
            menu = menu.item(item(
                row,
                &icons::FOLDER_MINUS,
                t!("explorer.remove-from-group"),
                leave,
            ));
        }
    }
    let siblings = explorer.siblings(row);
    if let Some(index) = siblings.iter().position(|id| *id == row) {
        let group = explorer.rows.parent(row).filter(|id| *id != UNGROUPED);
        let shift = |icon, label, before: Option<&&str>| {
            let (group, before) = (group.map(str::to_owned), before.map(|id| (*id).to_owned()));
            item(row, icon, label, move |nesso, row, _| {
                move_to(nesso, row, group.as_deref(), before.as_deref());
            })
        };
        if index > 0 {
            let before = siblings.get(index - 1);
            menu = menu.item(shift(&icons::ARROW_UP, t!("explorer.move-up"), before));
        }
        if index + 1 < siblings.len() {
            let before = siblings.get(index + 2);
            menu = menu.item(shift(&icons::ARROW_DOWN, t!("explorer.move-down"), before));
        }
    }
    menu.separator()
        .item(item(row, &icons::TRASH, t!("delete"), |nesso, row, _| {
            delete(nesso, row)
        }))
        .on_close(|nesso: &mut Nesso| nesso.explorer.menu = None)
        .build_overlay(theme, overlays);
}

fn groups(explorer: &Explorer, row: &str, current: Option<&str>) -> Vec<MenuEntry> {
    let new = item(
        row,
        &icons::FOLDER_PLUS,
        t!("new-group"),
        |nesso, row, tx| {
            let Some(project) = nesso.explorer.record(row).cloned() else {
                return;
            };
            let group = nesso.change(|storage, person| {
                storage.transaction("project.move-to-new-group", person, |commands| {
                    let group = commands.run("group.create", json!({ "name": "" }))?;
                    let place = json!({ "id": &*project.id, "group": group["id"] });
                    commands.run("project.move", place)?;
                    Ok(group)
                })
            });
            if let Some(id) = group.as_ref().and_then(|group| group["id"].as_str()) {
                nesso.explorer.rename(id, tx);
            }
        },
    );
    let mut entries = vec![MenuEntry::item(new)];
    for id in explorer.rows.children(None) {
        let shown = explorer.rows.get(id);
        let Some(group) = shown.filter(|row| row.record("group").is_some()) else {
            continue;
        };
        let is_current = current == Some(id);
        let (row, id_) = (row.to_owned(), id.to_owned());
        let choose = move |nesso: &mut Nesso| {
            nesso.explorer.menu = None;
            if !is_current {
                move_to(nesso, &row, Some(&id_), None);
            }
        };
        let choice = MenuItem::new(&*group.label).key(id).radio(is_current);
        entries.push(MenuEntry::item(choice.on_select(choose)));
    }
    entries
}

/// What the center shows: the open project, or the graph.
pub fn title(nesso: &Nesso) -> &str {
    let explorer = &nesso.explorer;
    let open = explorer.open.as_ref().and_then(|id| explorer.rows.get(id));
    match open {
        Some(project) => &project.label,
        None => t!("graph"),
    }
}

/// What to do when there is nothing yet.
pub fn first_launch(theme: &'static Theme) -> El {
    let new = Button::new(t!("new-project"))
        .variant(ButtonVariant::Submit)
        .icon(&icons::PLUS)
        .on_press(new_project);
    let import = Button::new(t!("import.name"))
        .variant(ButtonVariant::Outline)
        .icon(&icons::DOWNLOAD)
        .on_press(import::open);
    let import = import.build(theme).key(import::KEY);
    empty_state(
        theme,
        t!("first-launch.title"),
        t!("first-launch.text"),
        Some(col().gap(8.0).child(new.build(theme)).child(import)),
    )
}
