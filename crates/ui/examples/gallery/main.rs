//! Every component in every state, and screens made of them on sample data.
//!
//! ```sh
//! cargo run -p nesso-ui --example gallery
//! cargo run -p nesso-ui --example gallery -- --scene tree --settle --snap tree.png --theme dark
//! ```

mod colors;
mod explorer;
mod messages;
mod plane;
mod right_panel;
mod settings;

use nesso_ui::components::button::{Button, ButtonVariant, detailed};
use nesso_ui::components::choice::ComboboxState;
use nesso_ui::components::color_picker::MIXED;
use nesso_ui::components::context_menu::{MenuItem, context_menu};
use nesso_ui::components::icon_button::{icon_button, toggle_button};
use nesso_ui::components::link::link;
use nesso_ui::components::list_row::ListRow;
use nesso_ui::components::logo::logo;
use nesso_ui::components::note_editor::{Note, OriginalTexts, TextArea, note_editor};
use nesso_ui::components::note_view::note_view;
use nesso_ui::components::panel_header::{back, panel_header, title};
use nesso_ui::components::progress::progress;
use nesso_ui::components::tabs::tabs;
use nesso_ui::components::text_field::{TextInput, text_field};
use nesso_ui::components::tree::DropMark;
use nesso_ui::{FAMILIES, FONTS, Theme, icons, root, theme, tooltips};
use rune::{App, AppSpec, Cx, El, PointerPress, ScrollSpec, TextEdit, col, row, text};
use rune_kit::{SelectEvent, State};

type Scene = fn(&Gallery, &'static Theme, &mut Vec<El>) -> El;
type Open = fn(&mut Gallery);

struct Gallery {
    scene: Scene,
    /// With the list of scenes beside it; `--scene` shows the scene alone.
    listed: bool,
    dark: Option<bool>,
    explorer: explorer::Explorer,
    menu: Option<PointerPress>,
    right: right_panel::RightPanel,
    search: ComboboxState,
    /// The search result chosen last.
    chosen: String,
    /// Whether the dialog, the confirmation, or the toast is open.
    message: bool,
    checked: bool,
    note: Note,
    plane: plane::Plane,
    colors: colors::Colors,
    settings: settings::Settings,
}

impl Gallery {
    fn new() -> Self {
        Self {
            scene: explorer::tree,
            listed: true,
            dark: None,
            explorer: explorer::Explorer::new(),
            menu: None,
            right: right_panel::RightPanel::new(),
            search: ComboboxState::default(),
            chosen: String::new(),
            message: false,
            checked: false,
            note: Note::default(),
            plane: plane::Plane::new(),
            colors: colors::Colors::default(),
            settings: settings::Settings::default(),
        }
    }

    fn show(&mut self, scene: Scene) {
        *self = Self {
            scene,
            listed: false,
            dark: self.dark,
            ..Self::new()
        };
    }
}

/// A component's scenes start with the name of its file.
const SCENES: &[(&str, Open)] = &[
    ("button", |g| g.show(buttons)),
    ("icon-button", |g| g.show(icon_buttons)),
    ("icon-button-toggle", |g| g.show(toggle_buttons)),
    ("link", |g| g.show(links)),
    ("panel-header", |g| g.show(panel_headers)),
    ("context-menu", |g| {
        g.show(menu);
        g.menu = Some(PointerPress { x: 24.0, y: 72.0 });
    }),
    ("tree", |g| g.show(explorer::tree)),
    ("tree-rename", |g| {
        g.show(explorer::tree);
        g.explorer.rename("cells");
    }),
    ("tree-drop-between", |g| {
        g.show(explorer::tree);
        g.explorer.mark = Some(("genetics", DropMark::Above));
    }),
    ("tree-drop-into", |g| {
        g.show(explorer::tree);
        g.explorer.mark = Some(("no-projects", DropMark::Into));
    }),
    ("text-field", |g| g.show(text_fields)),
    ("note-editor", |g| g.show(note_editors)),
    ("note-editor-narrow", |g| {
        g.show(note_editors);
        g.right.pane.set_width(200.0);
    }),
    ("note-editor-review", |g| {
        g.show(|g, theme, _| {
            col().w(g.right.pane.width()).child(note_in_gallery(
                theme,
                "Note",
                &g.note,
                State::Rest,
            ))
        });
        g.note.edit = TextEdit::new(
            "Trees open their leaves in April.\nTrees open their leaves in May.\n\nThe first shoots are small.",
        );
        g.note.set_originals(Some(OriginalTexts {
            here: Some("Trees open their leaves in April.".into()),
            elsewhere: vec![
                "Trees open their leaves in May.\n\nThe first shoots are small.".into(),
            ],
            several: false,
        }));
    }),
    ("note-view", |g| g.show(note_views)),
    ("progress", |g| g.show(progress_bars)),
    ("tabs", |g| g.show(views)),
    ("tabs-options", |g| {
        g.show(|g, theme, _| settings::appearance(g, theme))
    }),
    ("list-row", |g| g.show(list_rows)),
    ("choice", |g| g.show(choice)),
    ("choice-open", |g| {
        g.show(choice);
        g.right.type_kind("");
    }),
    ("choice-new", |g| {
        g.show(choice);
        g.right.type_kind("exa");
    }),
    ("color-picker", |g| g.show(colors::buttons)),
    ("color-picker-preset", |g| {
        g.show(colors::buttons);
        g.colors.open("sage");
    }),
    ("color-picker-code", |g| {
        g.show(colors::buttons);
        g.colors.open("#3b82c4");
    }),
    ("color-picker-mixed", |g| {
        g.show(colors::buttons);
        g.colors.open(MIXED);
    }),
    ("section", |g| {
        g.show(|g, theme, _| col().w(320.0).child(right_panel::projects(g, theme)));
    }),
    ("checkbox", |g| g.show(messages::checkboxes)),
    ("scene", |g| g.show(plane::view)),
    ("select", |g| g.show(settings::selects)),
    ("switch", |g| {
        g.show(|g, theme, _| settings::switches(g, theme));
        g.settings.is_off[1] = true;
    }),
    ("select-open", |g| {
        g.show(settings::selects);
        g.settings.menu.step(SelectEvent::Open);
    }),
    ("settings", |g| {
        g.show(settings::view);
        g.message = true;
    }),
    ("settings-links", |g| {
        g.show(settings::view);
        g.message = true;
        g.settings.page = 1;
    }),
    ("theme-cards", |g| {
        g.show(|g, theme, _| col().w(480.0).child(settings::cards(g, theme)));
    }),
    ("logo", |g| g.show(|_, theme, _| logo(theme))),
    ("search", |g| {
        g.show(messages::search_dialog);
        messages::open_search(g, "mem");
    }),
    ("search-empty", |g| {
        g.show(messages::search_dialog);
        messages::open_search(g, "xyz");
    }),
    ("confirmation", |g| {
        g.show(messages::confirm);
        g.message = true;
    }),
    ("dialog", |g| {
        g.show(messages::choose_file);
        g.message = true;
    }),
    ("toast", |g| {
        g.show(messages::notifications);
        g.message = true;
    }),
    ("empty-state", |g| g.show(messages::empty)),
    ("split-view", |g| g.show(right_panel::view)),
    ("split-view-narrow", |g| {
        g.show(right_panel::view);
        g.right.pane.set_width(200.0);
    }),
];

fn buttons(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let variants = [
        ("Primary", ButtonVariant::Submit),
        ("Outline", ButtonVariant::Outline),
        ("Ghost", ButtonVariant::Ghost),
    ];
    let button = |(name, variant)| Button::new(name).variant(variant);
    let line = |label, make: &dyn Fn((&'static str, ButtonVariant)) -> Button| {
        states(theme, label, variants.map(|v| make(v).build(theme)))
    };
    col().gap(12.0).children([
        line("Rest", &button),
        line("Hover", &|v| button(v).state(State::Hover)),
        line("Pressed", &|v| button(v).state(State::Pressed)),
        line("Focus", &|v| button(v).state(State::Focus)),
        line("Disabled", &|v| button(v).disabled(true)),
        line("Icon", &|v| button(v).icon(&icons::PLUS)),
        states(
            theme,
            "Detailed",
            [(Some("3"), Some("in 5 days")), (Some("Space"), None)].map(|(key, detail)| {
                let button = Button::new("Good").variant(ButtonVariant::Outline);
                detailed(theme, button, "Good", key, detail)
            }),
        ),
    ])
}

fn note_views(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let note = "We forget most of it **within days**.\n\n- it costs *less* than [studying]\
                (https://example.com)\n- it works ~~worse~~ better\n\n> A quote";
    col().w(320.0).child(note_view::<Gallery>(theme, note))
}

fn progress_bars(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let bar = |(label, value)| progress(theme, label, value);
    let bars = [("5 left", 0.0), ("2 left", 0.6), ("None left", 1.0)].map(bar);
    col().w(320.0).gap(24.0).children(bars)
}

fn views(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let names = ["Map", "Review", "Reading"].map(String::from);
    let shown = |i| tabs(theme, "Views", &names, i, |_: &mut Gallery, _, _| {});
    col().gap(24.0).children([0, 1].map(shown))
}

fn links(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let line = |label, state| {
        let link = link(theme, "Choose another file").state(state);
        states(theme, label, [link.build(theme)])
    };
    col().gap(12.0).children([
        line("Rest", State::Rest),
        line("Hover", State::Hover),
        line("Focus", State::Focus),
    ])
}

fn toggle_buttons(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let line = |label, state| {
        let buttons = [
            (&icons::BOLD, "On", Some(true)),
            (&icons::ITALIC, "Off", Some(false)),
            (&icons::STRIKETHROUGH, "Only some", None),
        ];
        let button = |(icon, name, on)| toggle_button(icon, name, on).state(state).build(theme);
        states(theme, label, buttons.map(button))
    };
    col().gap(12.0).children([
        line("Rest", State::Rest),
        line("Hover", State::Hover),
        line("Focus", State::Focus),
    ])
}

fn icon_buttons(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let line = |label, state| {
        let buttons = [
            (&icons::PLUS, "New project"),
            (&icons::FOLDER_PLUS, "New group"),
        ];
        let button = |(icon, name)| icon_button(icon, name).state(state).build(theme);
        states(theme, label, buttons.map(button))
    };
    col().gap(12.0).children([
        line("Rest", State::Rest),
        line("Hover", State::Hover),
        line("Pressed", State::Pressed),
        line("Focus", State::Focus),
        line("Disabled", State::Disabled),
    ])
}

fn text_fields(g: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let (empty, long) = (
        TextEdit::new(""),
        TextEdit::new("A name too long for the field it is in"),
    );
    let input = |edit| TextInput::new(edit).placeholder("Untitled");
    col().w(200.0).gap(16.0).children([
        right_panel::name(g, theme),
        text_field(theme, "Empty", input(&empty)),
        text_field(theme, "Focus", input(&long).state(State::Focus)),
        text_field(theme, "Disabled", input(&long).disabled(true)),
        text_field(theme, "Invalid", input(&long).invalid(true)),
    ])
}

fn note_editors(g: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let words = "# Photosynthesis\nPlants turn **light** into *sugar*, in the `chloroplasts`, with \
                 ~~green~~ [water](https://nesso.how).\n\n## In short\n> Nothing in life is to be \
                 **feared**, it is only to be understood.";
    let lists = "- the first step needs light\n  - it makes oxygen, which leaves the plant\n\
                 - the second doesn't\n\n1. Read the chapter about the cell again\n2. Draw it\n\n\
                 - [x] a leaf seen up close, with its cells\n- [ ] a cell";
    let mut focus = TextEdit::new("- A **word** with the cursor in it, and *another*\n- the rest");
    focus.focused = true;
    focus.set_selection(6, 6);
    let tall = TextEdit::new([words, lists].join("\n\n"));
    let [empty, words, lists] = ["", words, lists].map(TextEdit::new);
    let editor = |label, edit, state| {
        let mut note = Note::default();
        note.edit = edit;
        note_in_gallery(theme, label, &note, state)
    };
    col().w(g.right.pane.width()).gap(16.0).children([
        editor("Empty", empty, State::Rest),
        editor("Focus", focus, State::Focus),
        editor("Words", words, State::Rest),
        editor("Lists", lists, State::Rest),
        editor("Tallest", tall, State::Rest),
    ])
}

fn note_in_gallery(theme: &Theme, label: &str, note: &Note, state: State) -> El {
    let input = TextArea::new(&note.edit).placeholder("Write it in your own words");
    note_editor(
        theme,
        label,
        note,
        input.state(state),
        |g: &mut Gallery| &mut g.note,
        |_| {},
        |g, _| g.note.set_originals(None),
    )
}

fn list_rows(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let row = |name| ListRow::new(name).on_press(|_: &mut Gallery| {});
    col().w(200.0).gap(2.0).children([
        row("Rest").build(theme),
        row("Hover").state(State::Hover).build(theme),
        row("Focus").state(State::Focus).build(theme),
        row("Selected").selected(true).build(theme),
        row("A name too long to fit in its row").build(theme),
    ])
}

fn choice(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    col().w(320.0).child(right_panel::kind(g, theme, overlays))
}

fn states<const N: usize>(theme: &Theme, label: &'static str, items: [El; N]) -> El {
    let name = text(label)
        .font(theme.ty.ui)
        .color(theme.c.text_muted)
        .w(72.0);
    row()
        .key(label)
        .gap(12.0)
        .center_y()
        .child(name)
        .children(items)
}

fn panel_headers(_: &Gallery, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let action = || icon_button(&icons::PLUS, "New project").build(theme);
    let long = "A title too long for the panel it is in";
    col().w(240.0).gap(24.0).children([
        panel_header(theme, title(theme, "Projects"), []),
        panel_header(theme, title(theme, "Projects"), [action()]),
        panel_header(theme, title(theme, long), [action()]),
        panel_header(theme, back(theme, long, |_: &mut Gallery| {}), [action()]),
    ])
}

fn menu(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let close = |g: &mut Gallery| g.menu = None;
    context_menu("menu", g.menu, "open-menu")
        .item(
            MenuItem::new("Rename")
                .icon(&icons::PENCIL)
                .on_select(close),
        )
        .item(
            MenuItem::new("Unavailable")
                .icon(&icons::PIN)
                .aria_disabled(true),
        )
        .separator()
        .item(MenuItem::new("Delete").icon(&icons::TRASH).on_select(close))
        .on_close(close)
        .build_overlay(theme, overlays);
    let open = Button::new("Open menu")
        .variant(ButtonVariant::Outline)
        .on_press(|g: &mut Gallery| g.menu = Some(PointerPress { x: 24.0, y: 72.0 }));
    row().child(open.build(theme).key("open-menu"))
}

fn view(g: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let dark = g.dark.unwrap_or(cx.system_dark());
    let theme = theme(dark);
    cx.help_look(tooltips(theme));
    let mut overlays = Vec::new();
    let scene = (g.scene)(g, theme, &mut overlays);
    let scene = col()
        .key("scene")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .px(24.0)
        .py(24.0)
        .child(scene);
    let list = g.listed.then(|| {
        let item = |label: &str| Button::new(label).variant(ButtonVariant::Ghost);
        let scenes = SCENES.iter().map(|&(name, open)| {
            let open = move |g: &mut Gallery| {
                open(g);
                g.listed = true;
            };
            item(name).on_press(open).build(theme).key(name)
        });
        let switch = item(if dark { "Light theme" } else { "Dark theme" })
            .on_press(move |g: &mut Gallery| g.dark = Some(!dark))
            .build(theme)
            .key("theme");
        col()
            .key("scenes")
            .h_full()
            .px(12.0)
            .pt(40.0)
            .pb(12.0)
            .gap(2.0)
            .fill(theme.c.bg_deep)
            .scroll(ScrollSpec::default())
            .child(switch)
            .children(scenes)
    });
    let frame = row()
        .w_full()
        .h_full()
        .fill(theme.c.bg_base)
        .children(list)
        .child(scene);
    root(frame, overlays)
}

fn main() {
    App::new(AppSpec {
        scenes: SCENES,
        fonts: FONTS,
        families: FAMILIES,
        ..AppSpec::new("Nesso components", (900.0, 640.0), Gallery::new, view)
    })
    .run();
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Mods, PhysicalInput, Runtime, WheelEvent};

    use super::*;

    #[test]
    fn every_component_has_a_scene() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/components");
        for file in std::fs::read_dir(folder).expect("the components folder exists") {
            let path = file.expect("the file can be read").path();
            let name = path
                .file_stem()
                .expect("it has a name")
                .to_string_lossy()
                .replace('_', "-");
            let has_scene = SCENES.iter().any(|(scene, _)| scene.starts_with(&name));
            assert!(
                has_scene,
                "add a scene named {name:?} to SCENES in the gallery"
            );
        }
    }

    #[test]
    fn a_scene_moves_what_is_under_the_pointer_or_itself() {
        let env = Env::new(false, 1.0);
        let mut ui = Runtime::new(Gallery::new(), view, (900.0, 640.0), env);
        ui.state.show(plane::view);
        let frames = |ui: &mut Runtime<Gallery>| {
            for _ in 0..3 {
                ui.frame(0.1);
            }
        };
        frames(&mut ui);
        // Everything is in the middle, at the largest scale it opens with.
        fn find(node: &rune::rune_json::Value, name: &str) -> Option<[f32; 2]> {
            if node["name"] == name {
                let side = |i: usize| node["bounds"][i].as_f64().expect("a number") as f32;
                return Some([side(0) + side(2) / 2.0, side(1) + side(3) / 2.0]);
            }
            let children = node.as_array().or_else(|| node["children"].as_array());
            children?.iter().find_map(|child| find(child, name))
        }
        let place =
            |ui: &Runtime<Gallery>, name| find(&ui.accessibility_json(), name).expect("shown");
        let drag = |ui: &mut Runtime<Gallery>, [x, y]: [f32; 2], [dx, dy]: [f32; 2]| {
            ui.pointer_move(x, y);
            ui.pointer_down(x, y);
            ui.pointer_move(x + dx / 2.0, y + dy / 2.0);
            ui.pointer_move(x + dx, y + dy);
            ui.pointer_up(x + dx, y + dy);
            frames(ui);
        };
        let memory = place(&ui, "Memory");
        drag(&mut ui, memory, [12.0, 24.0]);
        let moved = ui.state.plane.boxes[0].1;
        assert!(
            (moved[0] - 10.0).abs() < 0.01 && (moved[1] - 20.0).abs() < 0.01,
            "{moved:?}"
        );
        assert_eq!(ui.state.plane.selected, ["Sleep"]);

        // A click takes what is on top, and the empty space nothing.
        let over = place(&ui, "Under and over");
        drag(&mut ui, over, [0.0, 0.0]);
        assert_eq!(ui.state.plane.selected, ["Under and over"]);
        let sleep = place(&ui, "Sleep");
        drag(&mut ui, [60.0, 60.0], [-30.0, 5.0]);
        assert_eq!(place(&ui, "Sleep"), [sleep[0] - 30.0, sleep[1] + 5.0]);
        assert!(!ui.state.plane.selected.is_empty());
        drag(&mut ui, [60.0, 60.0], [0.0, 0.0]);
        assert!(ui.state.plane.selected.is_empty());

        // With Shift a click adds or takes away, and a drag takes what is whole in a rectangle.
        let shift = |ui: &mut Runtime<Gallery>, shift| {
            let mods = Mods {
                shift,
                ..Mods::default()
            };
            ui.physical_input(PhysicalInput::Modifiers(mods));
        };
        shift(&mut ui, true);
        let [sleep, memory] = [place(&ui, "Sleep"), place(&ui, "Memory")];
        for expected in [&["Sleep"][..], &["Sleep", "Memory"], &["Memory"]] {
            let at = if expected.len() == 2 { memory } else { sleep };
            drag(&mut ui, at, [0.0, 0.0]);
            assert_eq!(ui.state.plane.selected, expected);
        }
        drag(&mut ui, [60.0, 60.0], [0.0, 0.0]);
        assert_eq!(ui.state.plane.selected, ["Memory"]);
        let from = [sleep[0] + 100.0, sleep[1] - 40.0];
        drag(&mut ui, from, [-200.0, 80.0]);
        assert_eq!(ui.state.plane.selected, ["Sleep"]);
        assert_eq!(place(&ui, "Sleep"), sleep);
        drag(&mut ui, from, [-100.0, 80.0]);
        assert!(ui.state.plane.selected.is_empty());
        shift(&mut ui, false);

        // The wheel keeps still what is under the pointer.
        let ([x, y], other) = (place(&ui, "Sleep"), place(&ui, "Memory"));
        ui.wheel_event(WheelEvent::new(0.0, -30.0).at(x, y));
        frames(&mut ui);
        let [after, farther] = [place(&ui, "Sleep"), place(&ui, "Memory")];
        assert!((after[0] - x).abs() < 0.5 && (after[1] - y).abs() < 0.5);
        assert!((farther[0] - x).abs() < (other[0] - x).abs() - 10.0);

        // A click takes a curve from as far on the screen at any scale; a drag moves the plane.
        for _ in 0..2 {
            let [sleep, memory] = [place(&ui, "Sleep"), place(&ui, "Memory")];
            let scale = (sleep[0] - memory[0]) / (290.0 - 70.0 - moved[0]);
            let [x, y] = [243.0 - 290.0, 30.5 - 112.0].map(|by| by * scale);
            let above = |by| [sleep[0] + x, sleep[1] + y - by];
            drag(&mut ui, above(8.0), [0.0, 0.0]);
            assert_eq!(ui.state.plane.selected, ["Arrow"], "{scale}");
            drag(&mut ui, above(14.0), [0.0, 0.0]);
            assert!(ui.state.plane.selected.is_empty(), "{scale}");
            drag(&mut ui, above(0.0), [20.0, 10.0]);
            assert_eq!(place(&ui, "Sleep"), [sleep[0] + 20.0, sleep[1] + 10.0]);
            ui.wheel_event(WheelEvent::new(0.0, -90.0).at(sleep[0], sleep[1]));
            frames(&mut ui);
        }
    }

    #[test]
    fn a_choice_takes_a_listed_name_a_new_one_or_none() {
        let kind_after = |text: &str, keys: &[Key]| {
            let env = Env::new(false, 1.0);
            let mut ui = Runtime::new(Gallery::new(), view, (900.0, 640.0), env);
            ui.state.show(choice);
            ui.frame(0.0);
            let press = |ui: &mut Runtime<Gallery>, key| {
                let mods = Mods::default();
                ui.key(KeyEvent { key, mods });
                ui.frame(0.1);
            };
            press(&mut ui, Key::Tab);
            for letter in text.chars() {
                press(&mut ui, Key::Text(letter.into()));
            }
            for key in keys {
                press(&mut ui, key.clone());
            }
            ui.state.right.kind.clone()
        };
        assert_eq!(kind_after("", &[Key::Enter]), "causes");
        assert_eq!(kind_after("exa", &[Key::Enter]), "is an example of");
        assert_eq!(kind_after("exa", &[Key::Down, Key::Enter]), "exa");
        assert_eq!(kind_after("PRECEDE", &[Key::Enter]), "précède");
        assert_eq!(kind_after("precede", &[Key::Down, Key::Enter]), "precede");
        assert_eq!(kind_after("exa", &[Key::Escape]), "causes");
        assert_eq!(kind_after("exa", &[Key::Tab]), "causes");
        assert_eq!(kind_after("", &[Key::Backspace, Key::Enter]), "");
    }
}
