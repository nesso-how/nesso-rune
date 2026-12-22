//! The Explorer on made-up projects, to see the components together.

use nesso_ui::Theme;
use nesso_ui::components::context_menu::{MenuItem, context_menu};
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::panel_header::panel_header;
use nesso_ui::components::tree::{self, DropMark, RowExtras, Tree, TreeItem, TreeModel, TreeRow};
use nesso_ui::icons;
use rune::{El, PointerPress, Tx, col};

use crate::Gallery;

const KEY: &str = "projects";

pub struct Explorer {
    projects: TreeModel<Item>,
    open: String,
    pub menu: Option<(String, PointerPress)>,
    /// The row under one being dragged.
    pub mark: Option<(&'static str, DropMark)>,
    pub width: f32,
}

struct Item {
    name: String,
    detail: &'static str,
}

impl Explorer {
    pub fn new() -> Self {
        let mut projects = TreeModel::new().key(KEY);
        let mut add = |group: Option<&str>, id: &str, name: &str, detail| {
            let item = Item {
                name: name.into(),
                detail,
            };
            match group {
                Some(_) => projects.insert(group, id, item),
                None => projects.insert_branch(None, id, item),
            };
        };
        add(None, "pinned", "Pinned", "");
        add(Some("pinned"), "exam", "Biology exam", "Biology");
        add(None, "biology", "Biology", "");
        add(Some("biology"), "cells", "Cells", "");
        add(Some("biology"), "genetics", "Genetics", "");
        add(
            Some("biology"),
            "photosynthesis",
            "Photosynthesis and cellular respiration",
            "",
        );
        add(None, "history", "History", "");
        add(Some("history"), "no-projects", "No projects", "");
        add(None, "ungrouped", "Projects", "");
        add(Some("ungrouped"), "reading", "Reading list", "");
        projects.expand_all();
        projects.set_disabled("no-projects", true);
        projects.select("genetics");
        Self {
            projects,
            open: "genetics".into(),
            menu: None,
            mark: None,
            width: 260.0,
        }
    }

    pub fn rename(&mut self, id: &str) {
        if let Some(name) = self.projects.get(id).map(|item| item.name.clone()) {
            self.projects.begin_edit(id, name);
        }
    }
}

pub fn view(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let actions = [
        icon_button(&icons::FOLDER_PLUS, "New group").build(theme),
        icon_button(&icons::PLUS, "New project").build(theme),
    ];
    col()
        .w(g.explorer.width)
        .h_full()
        .fill(theme.c.bg_deep)
        .child(panel_header(theme, "", actions))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(8.0)
                .py(12.0)
                .child(tree(g, theme, overlays)),
        )
}

pub fn tree(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let menu = g.explorer.menu.as_ref();
    let target = menu.map(|(id, _)| id.clone()).unwrap_or_default();
    let close = |g: &mut Gallery| g.explorer.menu = None;
    context_menu("project-menu", menu.map(|(_, at)| *at), KEY)
        .item(
            MenuItem::new("Rename")
                .icon(&icons::PENCIL)
                .on_select(move |g: &mut Gallery| {
                    g.explorer.menu = None;
                    g.explorer.rename(&target);
                }),
        )
        .item(MenuItem::new("Pin").icon(&icons::PIN).on_select(close))
        .separator()
        .item(MenuItem::new("Delete").icon(&icons::TRASH).on_select(close))
        .on_close(close)
        .build_overlay(theme, overlays);

    let open_menu = |g: &mut Gallery, id: &str, at, _: &mut Tx| {
        g.explorer.menu = Some((id.to_owned(), at));
    };
    let muted = theme.c.text_muted;
    let rows = Tree::new(
        |g: &Gallery| &g.explorer.projects,
        |g: &mut Gallery| &mut g.explorer.projects,
        |item: &Item| &item.name,
    )
    .name("Projects")
    .row(move |item, row| {
        let label = TreeItem::new(&item.name);
        let label = if row.depth == 0 || row.is_disabled() {
            label.label_color(muted)
        } else {
            label
        };
        if item.detail.is_empty() {
            label
        } else {
            label.badge(item.detail)
        }
    })
    .open_on_click(true)
    .on_open(|g: &mut Gallery, id, _| g.explorer.open = id.to_owned())
    .on_rename(|g: &mut Gallery, id, name, _| {
        if let Some(item) = g.explorer.projects.get_mut(id) {
            item.name = name.to_owned();
        }
    })
    .on_menu(open_menu);
    let extras = move |g: &Gallery, item: &Item, row: &TreeRow| {
        let id = row.id.to_owned();
        let action =
            icon_button(&icons::ELLIPSIS, "More").on_press(move |g: &mut Gallery, tx: &mut Tx| {
                let at = tx.press_point().map(|p| PointerPress {
                    x: p.window_x,
                    y: p.window_y,
                });
                g.explorer.menu = at.map(|at| (id.clone(), at));
            });
        RowExtras {
            current: g.explorer.open == row.id,
            action: (row.depth > 0 && !row.is_disabled()).then(|| action.build(theme)),
            action_shown: g.explorer.menu.as_ref().is_some_and(|(id, _)| id == row.id),
            label: item.name.clone(),
            dragging: g.explorer.mark.is_some(),
            mark: g
                .explorer
                .mark
                .and_then(|(id, mark)| (id == row.id).then_some(mark)),
        }
    };
    tree::tree(theme, KEY, rows, g, extras, |_, _, _| {})
}
