//! The right panel on a made-up relation, beside an empty map, to see the components together.

use nesso_ui::Theme;
use nesso_ui::components::choice::{Choice, ComboboxState, choice};
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::panel_header::{panel_header, title};
use nesso_ui::components::section::section;
use nesso_ui::components::split_view::{PaneState, pane, split_view};
use nesso_ui::components::text_field::{TextInput, text_field};
use rune::{El, ScrollSpec, TextEdit, col, text};
use rune_kit::ComboboxEvent;

use crate::Gallery;

pub struct RightPanel {
    pub pane: PaneState,
    pub name: TextEdit,
    pub kind: String,
    pub kinds: Vec<String>,
    pub choice: ComboboxState,
    closed: bool,
}

impl RightPanel {
    pub fn new() -> Self {
        let kinds = [
            "belongs to",
            "causes",
            "is a necessary but not sufficient condition for",
            "is an example of",
            "précède",
        ];
        Self {
            pane: pane(360.0),
            name: TextEdit::new("Photosynthesis"),
            kind: "causes".into(),
            kinds: kinds.map(String::from).into(),
            choice: ComboboxState::default(),
            closed: false,
        }
    }

    /// Opens the list as if `text` was typed in the field.
    pub fn type_kind(&mut self, text: &str) {
        self.choice.step(ComboboxEvent::Toggle { current: None });
        self.choice.search_mut().replace_text(text);
    }
}

pub fn view(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let detail = "Add a concept to start this map.";
    let map = empty_state(theme, "No concepts yet", detail, None);
    let content = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(20.0)
        .gap(24.0)
        .scroll(ScrollSpec::default())
        .child(name(g, theme))
        .child(kind(g, theme, overlays))
        .child(projects(g, theme));
    let panel = col()
        .w_full()
        .h_full()
        .child(panel_header(theme, title(theme, "Relation"), []))
        .child(content);
    split_view(map)
        .inspector(&g.right.pane, |g: &mut Gallery| &mut g.right.pane, panel)
        .region_labels("", "Details")
        .grip_labels("", "Resize details")
        .build(theme)
}

pub fn name(g: &Gallery, theme: &'static Theme) -> El {
    let input = TextInput::new(&g.right.name).on_edit(|g: &mut Gallery| &mut g.right.name);
    text_field(theme, "Name", input)
}

pub fn kind(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let right = &g.right;
    let kind = Choice {
        key: "kind",
        label: "Type",
        value: &right.kind,
        names: &right.kinds,
        suggested: &[],
        create: |name| format!("Create “{name}”"),
        clear: "Clear type",
        limit: 60,
    };
    let on_choose = |g: &mut Gallery, name: &str, _: &mut _| {
        let right = &mut g.right;
        right.kind = name.to_owned();
        if !name.is_empty() && !right.kinds.contains(&right.kind) {
            right.kinds.push(right.kind.clone());
        }
    };
    choice(
        theme,
        &right.choice,
        |g: &mut Gallery| &mut g.right.choice,
        kind,
        on_choose,
        overlays,
    )
}

pub fn projects(g: &Gallery, theme: &'static Theme) -> El {
    let line = |name| {
        text(name)
            .font(theme.ty.ui)
            .color(theme.c.text_base)
            .truncate()
            .py(6.0)
    };
    section(
        theme,
        "in-projects",
        "Projects",
        "2",
        !g.right.closed,
        |g: &mut Gallery, _| g.right.closed = !g.right.closed,
        [
            line("Biology"),
            line("Photosynthesis and cellular respiration"),
        ],
    )
}
