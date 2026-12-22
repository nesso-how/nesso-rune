#![allow(clippy::unwrap_used)] // Temporary code, deleted with the spike.

mod core;
mod graph;
mod note;
mod plugin;

use graph::Overview;
use note::Note;
use plugin::Plugin;
use rune::{
    App, AppHandle, AppSpec, Cx, El, FileDialogOptions, Phase, TextEdit, Tx, col, el, hex, row,
    text, tok::type_,
};
use rune_headless::zoom_pan::bind_canvas;
use rune_kit::{Button, ButtonVariant, Kit, TextArea};
use std::{path::Path, rc::Rc, time::Instant};

/// Renderer plugins in `plugins/`, after the built-in Rust renderer.
const PLUGINS: [(&str, &str); 2] = [
    ("overview", "Overview JS"),
    ("conceptmap", "Concept map JS"),
];

struct State {
    graph: Overview,
    plugins: [Plugin; PLUGINS.len()],
    /// 0 for the built-in Rust renderer, else a plugin's index + 1.
    renderer: usize,
    note: Option<Note>,
    error: Option<String>,
    handle: Option<AppHandle<Self>>,
    loading: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            graph: Overview::default(),
            plugins: PLUGINS.map(|(name, _)| Plugin::new(name)),
            renderer: 0,
            note: None,
            error: None,
            handle: None,
            loading: false,
        }
    }
}

impl State {
    fn loaded(&mut self, result: Result<Overview, String>) {
        self.loading = false;
        match result {
            Ok(graph) => {
                for plugin in &self.plugins {
                    plugin.load(&graph);
                }
                self.graph = graph;
                self.note = None;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn select(&mut self, concept: usize) {
        if self
            .note
            .as_ref()
            .is_none_or(|note| note.concept != concept)
        {
            let edit = TextEdit::new(&self.graph.graph().concepts[concept].notes);
            self.note = Some(Note { concept, edit });
        }
    }

    /// Stores the open note in the document. Plugins don't read notes, so they keep theirs.
    fn save_note(&mut self) {
        let Some(note) = &self.note else { return };
        let graph = self.graph.graph_mut();
        let operation = core::Operation::Notes {
            concept: graph.concepts[note.concept].id.clone(),
            notes: note.edit.text.clone(),
        };
        if let Err(error) = graph.apply(operation) {
            eprintln!("document: {error}");
        }
    }
}

fn load(path: &Path) -> Result<Overview, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let start = Instant::now();
    let graph = core::parse(&bytes);
    eprintln!(
        "{}: parse {:.2} ms",
        path.display(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    let graph = graph?;
    let start = Instant::now();
    let overview = Overview::new(graph);
    eprintln!(
        "{}: layout {:.2} ms",
        path.display(),
        start.elapsed().as_secs_f64() * 1000.0
    );
    Ok(overview)
}

fn open(state: &mut State, tx: &mut Tx) {
    if state.loading {
        return;
    }
    state.loading = true;
    tx.open_file(
        FileDialogOptions::default().filter("Nesso document", &["jsonld", "json"]),
        |state: &mut State, result, _| match result {
            Ok(Some(path)) => {
                let Some(handle) = state.handle.clone() else {
                    state.loaded(Err("Window is not ready".into()));
                    return;
                };
                if let Err(error) = rune::task::spawn("layout graph", move || {
                    let result = load(&path);
                    handle.update(move |state, tx| {
                        state.loaded(result);
                        tx.instant();
                    });
                }) {
                    state.loaded(Err(error.to_string()));
                }
            }
            Ok(None) => state.loading = false,
            Err(error) => state.loaded(Err(error.to_string())),
        },
    );
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let (width, height) = cx.window_size();
    let dark = cx.system_dark();
    let pane = match state.renderer.checked_sub(1) {
        Some(index) => bind_canvas(
            state.plugins[index]
                .view(cx, [width, height])
                .key(PLUGINS[index].0),
            Rc::new(move |state: &mut State| &mut state.plugins[index].camera),
            PLUGINS[index].0.into(),
        )
        .on_drag(move |state: &mut State, drag, tx| {
            if let Some((on_drag, event)) = state.plugins[index].drag(drag, tx) {
                on_drag.run(state, tx, event);
            }
        }),
        None => builtin(state, [width, height], dark),
    };
    let [button, border, hover, foreground, error] = if dark {
        ["#26282c", "#42454b", "#33363b", "#e3e5e8", "#ffa394"]
    } else {
        ["#ffffff", "#dcdfe3", "#f1f2f4", "#2f3237", "#a12822"]
    }
    .map(|color| hex(color).unwrap());
    let fill = button;
    let button = |key: &str, x: f32, width: f32, label: &str| {
        el().key(key)
            .absolute(x, 16.0)
            .size(width, 34.0)
            .center()
            .radius(8.0)
            .fill(fill)
            .border(1.0, border)
            .hover_fill(hover)
            .focusable(true)
            .role("button")
            .label(label)
            .child(text(label).color(foreground))
    };
    let mut root = el()
        .w_full()
        .h_full()
        .child(pane)
        .child(button("open", 16.0, 84.0, "Open…").on_press(open))
        .child(
            button(
                "renderer",
                108.0,
                120.0,
                match state.renderer.checked_sub(1) {
                    Some(index) => PLUGINS[index].1,
                    None => "Rust",
                },
            )
            .on_press(|state: &mut State| {
                state.renderer = (state.renderer + 1) % (PLUGINS.len() + 1)
            }),
        );
    if let Some(message) = &state.error {
        root = root.child(
            text(message)
                .absolute(236.0, 16.0)
                .size((width - 252.0).max(1.0), 34.0)
                .padding(8.0)
                .fill(fill)
                .radius(8.0)
                .color(error)
                .truncate(),
        );
    }
    if let Some(note) = &state.note {
        let concept = &state.graph.graph().concepts[note.concept];
        root = root.child(
            note_panel(note, &concept.label, height, &Kit::neutral(dark))
                .absolute((width - 336.0).max(16.0), 16.0),
        );
    }
    root
}

fn note_panel(note: &Note, title: &str, height: f32, k: &Kit) -> El {
    let edit = &note.edit;
    let selection = edit.focused.then(|| edit.range());
    let look = note::look(&edit.text, selection, k.c.text_accent, k.c.layer_03);
    let field = TextArea::new(edit)
        .plain()
        .width(None)
        .max_height((height - 96.0).max(80.0))
        .return_inserts_newline(true)
        .label("Note")
        .placeholder("Write a note…")
        .decorations(look.spans)
        .conceal(look.hidden)
        .replace_ranges(look.bullets)
        .on_edit_opt(|state: &mut State| state.note.as_mut().map(|note| &mut note.edit))
        .on_change(|state: &mut State, _| state.save_note())
        .on_key(|state: &mut State, key, _| {
            let Some(note) = &mut state.note else {
                return false;
            };
            let handled = note::shortcut(&mut note.edit, key);
            if handled {
                state.save_note();
            }
            handled
        })
        .build(k);
    let close = Button::new("Close")
        .variant(ButtonVariant::Ghost)
        .on_press(|state: &mut State| state.note = None)
        .build(k);
    let title = text(title).font(type_::TITLE).color(k.c.text_base);
    col()
        .key("note")
        .w(320.0)
        .padding(8.0)
        .gap(4.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_base)
        .child(
            row()
                .w_full()
                .center_y()
                .padding(4.0)
                .child(title.truncate().grow(1.0))
                .child(close),
        )
        // A field per concept, so its scroll and undo don't carry over.
        .child(
            el().key(format!("note-{}", note.concept))
                .w_full()
                .child(field),
        )
}

fn builtin(state: &State, viewport: [f32; 2], dark: bool) -> El {
    let pane = state
        .graph
        .draw(viewport, dark)
        .key("graph")
        .focusable(true)
        .tab_index(-1)
        .on_pointer_move_local(|state: &mut State, event, tx| {
            if !state
                .graph
                .hover((!event.pressing).then_some([event.x, event.y]))
            {
                tx.live_only();
            }
        })
        .on_hover_change(|state: &mut State, inside, tx| {
            if inside || !state.graph.hover(None) {
                tx.live_only();
            }
        });
    bind_canvas(
        pane,
        Rc::new(|state: &mut State| &mut state.graph.camera),
        "graph".into(),
    )
    .on_drag(|state: &mut State, drag, tx| {
        if drag.phase == Phase::Down {
            tx.focus("graph", false);
        }
        if let Some(concept) = state.graph.drag(drag, tx) {
            state.select(concept);
        }
    })
}

fn scene(state: &mut State, name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name);
    state.loaded(load(&path));
}

fn main() {
    let app = App::new(AppSpec {
        setup: Some(|state: &mut State, waker| {
            for plugin in &state.plugins {
                plugin.script.set_waker(waker.clone());
            }
        }),
        poll: Some(|state: &mut State, now, tx| {
            let mut busy = state.graph.tick(tx);
            let mut operations = Vec::new();
            let mut selected = None;
            for plugin in &mut state.plugins {
                busy |= plugin.script.poll(now, tx);
                operations.extend(plugin.take_operations());
                busy |= plugin.refit(tx);
                selected = plugin.take_selected().or(selected);
            }
            if let Some(id) = selected
                && let concepts = &state.graph.graph().concepts
                && let Some(concept) = concepts.iter().position(|concept| concept.id == id)
            {
                busy = true;
                state.select(concept);
            }
            if !operations.is_empty() {
                busy = true;
                for operation in operations {
                    if let Err(error) = state.graph.graph_mut().apply(operation) {
                        eprintln!("document: {error}");
                    }
                }
                for plugin in &state.plugins {
                    plugin.load(&state.graph);
                }
            }
            busy
        }),
        scenes: &[
            ("fixture", |state| {
                scene(state, "nesso-understanding.jsonld")
            }),
            ("plugin-fixture", |state| {
                scene(state, "nesso-understanding.jsonld");
                state.renderer = 1;
            }),
            ("conceptmap-fixture", |state| {
                scene(state, "nesso-understanding.jsonld");
                state.renderer = 2;
            }),
            ("synthetic-1000", |state| {
                scene(state, "synthetic-1000.jsonld")
            }),
            ("synthetic-5000", |state| {
                scene(state, "synthetic-5000.jsonld")
            }),
        ],
        ..AppSpec::new("Nesso Graph", (1100.0, 780.0), State::default, view)
    });
    let handle = app.handle();
    app.init(move || State {
        handle: Some(handle),
        ..State::default()
    })
    .run();
}
