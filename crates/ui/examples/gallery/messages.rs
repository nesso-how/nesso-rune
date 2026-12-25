//! Search and messages, which open over the rest.

use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::checkbox::Checkbox;
use nesso_ui::components::confirmation::confirmation;
use nesso_ui::components::dialog::dialog;
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::link::link;
use nesso_ui::components::search::{Fold, ResultGroup, Search, SearchResult, open, search};
use nesso_ui::components::toast::{Tone, toast, toasts};
use nesso_ui::{Theme, icons};
use rune::{El, TextEdit, col, row};
use rune_kit::State;

use crate::Gallery;

const PROJECTS: &[(&str, &str)] = &[
    ("Memory", "Psychology"),
    (
        "Methods of research in the cognitive sciences",
        "Psychology",
    ),
];
const CONCEPTS: &[(&str, &str)] = &[
    ("Long-term memory", "Memory"),
    ("Mémoire de travail", "Memory"),
    ("Metacognition", "No project"),
    ("Spaced repetition", "Memory"),
    (
        "Working memory",
        "Memory, Methods of research in the cognitive sciences",
    ),
];

pub fn open_search(g: &mut Gallery, query: &str) {
    open(&mut g.search);
    let field = g.search.search_mut();
    *field = TextEdit::new(query);
    field.focused = true;
}

pub fn search_dialog(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let query = &g.search.search().text;
    let group = |title: &str, icon, all: &[(&str, &str)]| ResultGroup {
        title: title.into(),
        results: all
            .iter()
            .filter(|(name, _)| Fold::default().contains(name, query))
            .map(|(name, detail)| SearchResult {
                id: format!("{title}/{name}"),
                icon,
                name: (*name).into(),
                detail: (*detail).into(),
            })
            .collect(),
    };
    let content = Search {
        key: "search",
        label: "Search",
        empty: "No results",
        groups: vec![
            group("Projects", &icons::WORKFLOW, PROJECTS),
            group("Concepts", &icons::CIRCLE, CONCEPTS),
        ],
        limit: usize::MAX,
        focus_return: "open-search",
    };
    search(
        theme,
        &g.search,
        |g: &mut Gallery| &mut g.search,
        content,
        |g: &mut Gallery, id, _| g.chosen = id.to_owned(),
        overlays,
    );
    let label = format!("Search {}", g.chosen);
    let button = Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(|g: &mut Gallery| open(&mut g.search));
    row().child(button.build(theme).key("open-search"))
}

pub fn confirm(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let close = |g: &mut Gallery| g.message = false;
    let button = |name, variant| {
        Button::new(name)
            .variant(variant)
            .on_press(close)
            .build(theme)
    };
    let concepts = Checkbox::new(g.checked)
        .label("Keep the 3 concepts that are only in this project")
        .wrap()
        .on_toggle(|g: &mut Gallery| g.checked = !g.checked)
        .build(theme);
    confirmation(
        "delete",
        "Delete “Biology”?",
        "Concepts that are only in this project are deleted too, with their relations. The others \
         stay in the graph. You can undo this.",
        Some(concepts),
        [
            button("Cancel", ButtonVariant::Outline),
            button("Delete", ButtonVariant::Submit),
        ],
    )
    .open(g.message)
    .focus_return("open-message")
    .on_close(close)
    .build(theme, overlays);
    open_message(theme, "Delete project")
}

pub fn choose_file(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let close = |g: &mut Gallery| g.message = false;
    let another = link(theme, "Choose another file").on_press(close);
    let button = |name, variant| Button::new(name).variant(variant).on_press(close);
    let buttons = [
        button("Cancel", ButtonVariant::Outline),
        button("Import", ButtonVariant::Submit),
    ];
    dialog(
        "import",
        "Import a file",
        row().child(another.build(theme)),
        buttons.map(|button| button.build(theme)),
    )
    .open(g.message)
    .focus_return("open-message")
    .on_close(close)
    .build(theme, overlays);
    open_message(theme, "Import")
}

pub fn notifications(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let close = |g: &mut Gallery| g.message = false;
    let button = |name| {
        let button = Button::new(name).variant(ButtonVariant::Outline);
        button.on_press(close)
    };
    let full = "The disk is full; free some space, then try again";
    let asks = "It would see all of it, and what it reads can reach the service it runs on. \
                Changes can be undone until you close Nesso.";
    let shown = [
        toast(
            theme,
            "save",
            Tone::Warning,
            "The last changes aren't saved",
            Some(full),
            [button("Retry")],
        ),
        toast(
            theme,
            "agent",
            Tone::Question,
            "claude wants to use the document",
            Some(asks),
            ["Refuse", "Read only", "Read and edit"].map(button),
        ),
        toast(
            theme,
            "imported",
            Tone::Info,
            "Imported 3 projects and 24 concepts",
            None,
            [button("Undo")],
        )
        .on_close(close)
        .progress(0.6),
    ];
    overlays.push(toasts(theme, None, shown.into_iter().filter(|_| g.message)));
    open_message(theme, "Notify")
}

fn open_message(theme: &'static Theme, label: &str) -> El {
    let button = Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(|g: &mut Gallery| g.message = true);
    row().child(button.build(theme).key("open-message"))
}

pub fn empty(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let action = Button::new("New project")
        .variant(ButtonVariant::Submit)
        .icon(&icons::PLUS)
        .build(theme);
    let detail = "A project holds the concepts of one subject and how they connect.";
    empty_state(theme, "What are you studying?", detail, Some(action))
}

pub fn checkboxes(g: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let toggle = |g: &mut Gallery| g.checked = !g.checked;
    let checkbox = |label: &str, on| Checkbox::new(on).label(label);
    col().gap(12.0).children([
        checkbox("Press me", g.checked)
            .on_toggle(toggle)
            .build(theme),
        checkbox("Off", false).build(theme),
        checkbox("On", true).build(theme),
        checkbox("Focus", true).state(State::Focus).build(theme),
        checkbox("Disabled", true).disabled(true).build(theme),
    ])
}
