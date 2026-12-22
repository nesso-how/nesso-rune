//! The groups and projects on the left, and what a person can do to them.

use crate::{
    messages::Question,
    window::{Nesso, Phase},
};
use nesso_core::{Document, Fields, Record, Value};
use nesso_host::orphans;
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::context_menu::{MenuEntry, MenuItem, context_menu};
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::panel_header::window_header;
use nesso_ui::components::tree::{self, RowExtras, Tree, TreeItem, TreeModel};
use nesso_ui::{Theme, icons};
use rune::{El, Icon, PointerPress, Tx, col};
use serde_json::json;
use std::sync::Arc;

pub const KEY: &str = "projects";
/// Rows that aren't records. A record's row has its id, and a pinned project has a second row.
const PINNED: &str = "pinned";
const UNGROUPED: &str = "ungrouped";
const PINNED_ROW: &str = "pinned:";

pub struct Explorer {
    rows: TreeModel<Row>,
    /// The id of the open project.
    pub open: Option<String>,
    pub menu: Option<(String, PointerPress)>,
    pub groups_open: bool,
    /// No projects and no concepts, as at the first launch.
    empty: bool,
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
            ..Self::text(match name(record) {
                "" => "Untitled",
                name => name,
            })
        }
    }

    fn record(&self, type_name: &str) -> Option<&Record> {
        let record = self.record.as_deref();
        record.filter(|record| &*record.type_name == type_name)
    }
}

impl Explorer {
    pub fn new() -> Self {
        Self {
            rows: TreeModel::new().key(KEY),
            open: None,
            menu: None,
            groups_open: false,
            empty: false,
        }
    }

    pub fn show(&mut self, document: &Document) {
        let roots = self.rows.children(None);
        let closed = roots.filter(|id| !self.rows.is_expanded(id));
        let closed: Vec<_> = closed.map(str::to_owned).collect();
        let cursor = self.rows.cursor().map(str::to_owned);
        self.rows.clear();

        let projects = by_name(document, "project");
        for record in projects.iter().filter(|record| pinned(record)) {
            if !self.rows.contains(PINNED) {
                self.rows.insert_branch(None, PINNED, Row::text("Pinned"));
            }
            let group = record.reference("group").and_then(|id| document.get(id));
            let row = Row {
                detail: group.map_or(String::new(), |group| Row::of(group).label),
                ..Row::of(record)
            };
            let id = format!("{PINNED_ROW}{}", record.id);
            self.rows.insert(Some(PINNED), id, row);
        }
        for group in by_name(document, "group") {
            self.rows.insert_branch(None, &*group.id, Row::of(&group));
        }
        for record in &projects {
            let group = record.reference("group").map_or(UNGROUPED, |id| id);
            if !self.rows.contains(group) {
                self.rows.insert_branch(None, group, Row::text("Projects"));
            }
            self.rows.insert(Some(group), &*record.id, Row::of(record));
        }
        let roots = self.rows.children(None).map(str::to_owned);
        for id in roots.collect::<Vec<_>>() {
            if !self.rows.has_children(&id) {
                let line = format!("empty:{id}");
                self.rows
                    .insert(Some(&id), &*line, Row::text("No projects"));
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
        self.open.take_if(|id| document.get(id).is_none());
        self.empty = projects.is_empty() && list(document, "concept").is_empty();
    }

    pub fn rename(&mut self, row: &str, tx: &mut Tx) {
        self.rows.reveal(row, tx);
        let record = self.rows.get(row).and_then(|row| row.record.clone());
        if let Some(record) = record {
            self.rows.begin_edit(row, name(&record));
        }
    }
}

fn list(document: &Document, type_name: &str) -> Vec<Arc<Record>> {
    let records = document.list(type_name, &Fields::new());
    records.expect("the core declares Nesso's types")
}

fn by_name(document: &Document, type_name: &str) -> Vec<Arc<Record>> {
    let mut records = list(document, type_name);
    records.sort_by_cached_key(|record| name(record).to_lowercase());
    records
}

fn name(record: &Record) -> &str {
    match record.fields.get("name") {
        Some(Value::Text(name)) => name,
        _ => "",
    }
}

fn pinned(record: &Record) -> bool {
    record.fields.get("pinned") == Some(&Value::Bool(true))
}

/// Creates it without a name, with the cursor where the name goes.
fn create(nesso: &mut Nesso, what: &str, tx: &mut Tx) -> Option<String> {
    let answer = nesso.run(&format!("{what}.create"), json!({ "name": "" }))?;
    let id = answer["id"].as_str()?.to_owned();
    nesso.explorer.rename(&id, tx);
    Some(id)
}

fn new_project(nesso: &mut Nesso, tx: &mut Tx) {
    if let Some(id) = create(nesso, "project", tx) {
        nesso.explorer.open = Some(id);
    }
}

fn update(nesso: &mut Nesso, row: &str, field: &str, value: impl Into<serde_json::Value>) {
    let row = nesso.explorer.rows.get(row);
    if let Some(record) = row.and_then(|row| row.record.clone()) {
        let command = format!("{}.update", record.type_name);
        nesso.run(&command, json!({ "id": &*record.id, field: value.into() }));
    }
}

fn set_name(nesso: &mut Nesso, row: &str, name: &str) {
    let name = name.trim();
    if !name.is_empty() {
        update(nesso, row, "name", name);
    }
}

/// Keeps the name being written, as leaving its field does.
pub fn finish_rename(nesso: &mut Nesso) {
    if let Some((row, name)) = nesso.explorer.rows.take_edit() {
        set_name(nesso, &row, &name);
    }
}

fn delete(nesso: &mut Nesso, row: &str) {
    let (Phase::Open(storage), Some(row)) = (&nesso.phase, nesso.explorer.rows.get(row)) else {
        return;
    };
    let Some(record) = &row.record else { return };
    let (id, name) = (record.id.to_string(), row.label.clone());
    nesso.question = Some(if row.record("group").is_some() {
        Question::DeleteGroup { id, name }
    } else {
        Question::DeleteProject {
            only_here: orphans(storage.document(), &id).len(),
            id,
            name,
            keep: false,
        }
    });
}

/// `start` is what the system's buttons take of the first row.
pub fn view(nesso: &Nesso, theme: &'static Theme, start: f32, overlays: &mut Vec<El>) -> El {
    menu(nesso, theme, overlays);
    let new_group = |nesso: &mut Nesso, tx: &mut Tx| {
        create(nesso, "group", tx);
    };
    let actions = [
        icon_button(&icons::FOLDER_PLUS, "New group").on_press(new_group),
        icon_button(&icons::PLUS, "New project").on_press(new_project),
    ];
    let actions = actions.map(|button| button.build(theme));
    let rows = col().w_full().grow(1.0).min_h(0.0).px(8.0).py(12.0);
    col()
        .w_full()
        .h_full()
        .fill(theme.c.bg_deep)
        .child(window_header(theme, (start, 0.0), "", actions))
        .child(rows.child(self::rows(nesso, theme)))
}

fn rows(nesso: &Nesso, theme: &'static Theme) -> El {
    let muted = theme.c.text_muted;
    let rows = Tree::new(
        |nesso: &Nesso| &nesso.explorer.rows,
        |nesso: &mut Nesso| &mut nesso.explorer.rows,
        |row| &row.label,
    )
    .name("Projects")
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
        nesso.explorer.open = Some(row.strip_prefix(PINNED_ROW).unwrap_or(row).into())
    })
    .on_rename(|nesso: &mut Nesso, row, name, _| set_name(nesso, row, name))
    .on_menu(|nesso: &mut Nesso, row, at, _| open_menu(nesso, row, at));
    tree::tree(theme, KEY, rows, nesso, move |nesso, item, row| {
        let id = row.id.to_owned();
        let button = icon_button(&icons::ELLIPSIS, "More");
        let button = button.on_press(move |nesso: &mut Nesso, tx: &mut Tx| {
            if let Some(at) = tx.press_point() {
                let (x, y) = (at.window_x, at.window_y);
                open_menu(nesso, &id, PointerPress { x, y });
            }
        });
        let menu = nesso.explorer.menu.as_ref();
        RowExtras {
            current: nesso.explorer.open.as_deref() == Some(row.id),
            action: item.record.as_ref().map(|_| button.build(theme)),
            action_shown: menu.is_some_and(|(open, _)| open == row.id),
        }
    })
}

fn open_menu(nesso: &mut Nesso, row: &str, at: PointerPress) {
    let shown = nesso.explorer.rows.get(row);
    if shown.is_some_and(|row| row.record.is_some()) {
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
        "Rename",
        |nesso, row, tx| nesso.explorer.rename(row, tx),
    ));
    let project = explorer.rows.get(row).and_then(|row| row.record("project"));
    if let Some(project) = project {
        let group = project.reference("group").map(|id| &**id);
        let pin = !pinned(project);
        let (icon, label) = if pin {
            (&icons::PIN, "Pin")
        } else {
            (&icons::PIN_OFF, "Unpin")
        };
        menu = menu
            .item(item(row, icon, label, move |nesso, row, _| {
                update(nesso, row, "pinned", pin);
            }))
            .item(
                MenuItem::new("Move to group")
                    .icon(&icons::FOLDER_INPUT)
                    .submenu(groups(explorer, row, group), explorer.groups_open)
                    .on_submenu(|nesso: &mut Nesso, open| nesso.explorer.groups_open = open),
            );
        if group.is_some() {
            let leave = |nesso: &mut Nesso, row: &str, _: &mut Tx| {
                update(nesso, row, "group", json!(null));
            };
            menu = menu.item(item(row, &icons::FOLDER_MINUS, "Remove from group", leave));
        }
    }
    menu.separator()
        .item(item(row, &icons::TRASH, "Delete", |nesso, row, _| {
            delete(nesso, row)
        }))
        .on_close(|nesso: &mut Nesso| nesso.explorer.menu = None)
        .build_overlay(theme, overlays);
}

fn groups(explorer: &Explorer, row: &str, current: Option<&str>) -> Vec<MenuEntry> {
    let new = item(row, &icons::FOLDER_PLUS, "New group", |nesso, row, tx| {
        if let Some(group) = create(nesso, "group", tx) {
            update(nesso, row, "group", &*group);
            nesso.explorer.rename(&group, tx);
        }
    });
    let mut entries = vec![MenuEntry::item(new)];
    for id in explorer.rows.children(None) {
        let shown = explorer.rows.get(id);
        let Some(group) = shown.filter(|row| row.record("group").is_some()) else {
            continue;
        };
        let (row, id_) = (row.to_owned(), id.to_owned());
        let choose = move |nesso: &mut Nesso| {
            nesso.explorer.menu = None;
            update(nesso, &row, "group", &*id_);
        };
        let choice = MenuItem::new(&*group.label)
            .key(id)
            .radio(current == Some(id));
        entries.push(MenuEntry::item(choice.on_select(choose)));
    }
    entries
}

/// The open project's name, if any.
pub fn title(nesso: &Nesso) -> &str {
    let explorer = &nesso.explorer;
    let open = explorer.open.as_ref().and_then(|id| explorer.rows.get(id));
    open.map_or("", |project| &project.label)
}

/// What to do when there is nothing yet. The concepts of a project come with the right panel.
pub fn center(nesso: &Nesso, theme: &'static Theme) -> Option<El> {
    let new = Button::new("New project")
        .variant(ButtonVariant::Submit)
        .icon(&icons::PLUS)
        .on_press(new_project);
    nesso.explorer.empty.then(|| {
        empty_state(
            theme,
            "What are you studying?",
            "A project holds the concepts of one subject and how they connect.",
            Some(new.build(theme)),
        )
    })
}
