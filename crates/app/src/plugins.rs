//! What connects plugins to Nesso: those that come with the program, what their views and sections
//! are made of and where they go, and what their events do.

use crate::{center, clipboard, components, details, window::Nesso, window::Phase, window::now};
use nesso_host::{self as host, Caller, Context, Plugins, Sources, View, storage::Storage};
use nesso_ui::components::button::Button;
use nesso_ui::components::empty_state::empty_state;
use nesso_ui::components::scene::{Camera, Layer};
use nesso_ui::components::section::section;
use nesso_ui::{Theme, chosen_color, icons, language, t, theme};
use rune::{Color, El, Icon, Tx};
use rune_psychoscript::{Press, ScriptOptions};
use std::{
    any::Any,
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
};

/// What the views and the sections on screen do when something else than their elements asks for it.
/// Weak, because one can be drawn again without it, or never shown.
pub type Handlers = Rc<RefCell<BTreeMap<Handled, Weak<Press>>>>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Handled {
    /// The key that also presses a button: a capital letter, a digit, [`SPACE`], or [`ESCAPE`].
    Key(char),
    /// In the scene.
    Paste,
}

pub const SPACE: char = ' ';
pub const ESCAPE: char = '\u{1b}';

pub fn handler(nesso: &Nesso, of: Handled) -> Option<Rc<Press>> {
    nesso.handlers.borrow().get(&of)?.upgrade()
}

/// Has this do it as long as the element is on screen.
pub fn handles(handlers: &Handlers, of: Handled, press: &Rc<Press>, el: El) -> El {
    // When it is drawn again, and when it comes back as it was, without a call to this function.
    let last = Rc::downgrade(press);
    handlers.borrow_mut().insert(of, last.clone());
    let (added, press, removed) = (handlers.clone(), press.clone(), handlers.clone());
    el.on_mount_any(move |tx| {
        added.borrow_mut().insert(of, Rc::downgrade(&press));
        tx.live_only();
    })
    .on_unmount_any(move |tx| {
        let mut handlers = removed.borrow_mut();
        // Something else can have taken its place.
        if handlers.get(&of).is_some_and(|it| it.ptr_eq(&last)) {
            handlers.remove(&of);
        }
        tx.live_only();
    })
}

/// None enabled yet. All their scenes share one camera, because only one is shown at a time.
pub fn none(camera: Rc<Camera>, handlers: Handlers) -> Plugins {
    let options = components::all(camera, handlers)
        .into_iter()
        .fold(ScriptOptions::new(), ScriptOptions::node)
        .palette(Rc::new(color));
    Plugins::new(options, on_event, language::current(), now)
}

/// The plugins that come with the program. Nothing else tells them from the others.
pub fn bundled() -> [Sources; 4] {
    [maps(), review(), export(), import()]
}

/// Together with the themes, whose ids nobody else can have either.
pub fn with_themes() -> Vec<Sources> {
    bundled().into_iter().chain(theme_files()).collect()
}

fn export() -> Sources {
    Sources::new()
        .with(
            "package.json",
            include_str!("../../../plugins/export/package.json"),
        )
        .with("init.ts", include_str!("../../../plugins/export/init.ts"))
}

fn import() -> Sources {
    Sources::new()
        .with(
            "package.json",
            include_str!("../../../plugins/import/package.json"),
        )
        .with("init.ts", include_str!("../../../plugins/import/init.ts"))
}

pub fn maps() -> Sources {
    Sources::new()
        .with(
            "package.json",
            include_str!("../../../plugins/maps/package.json"),
        )
        .with("init.tsx", include_str!("../../../plugins/maps/init.tsx"))
        .with("boxes.js", include_str!("../../../plugins/maps/boxes.js"))
        .with("curves.js", include_str!("../../../plugins/maps/curves.js"))
}

pub fn review() -> Sources {
    Sources::new()
        .with(
            "package.json",
            include_str!("../../../plugins/review/package.json"),
        )
        .with("init.tsx", include_str!("../../../plugins/review/init.tsx"))
        .with("fsrs.ts", include_str!("../../../plugins/review/fsrs.ts"))
}

/// The one that a plugin chose from [`host::ICONS`].
pub fn icon(name: Option<&str>) -> &'static Icon {
    match name.unwrap_or_default() {
        "arrow-right" => &icons::ARROW_RIGHT,
        "book-open" => &icons::BOOK_OPEN,
        "clipboard-paste" => &icons::CLIPBOARD_PASTE,
        "copy" => &icons::COPY,
        "download" => &icons::DOWNLOAD,
        "file-down" => &icons::FILE_DOWN,
        "file-up" => &icons::FILE_UP,
        "folder" => &icons::FOLDER,
        "glasses" => &icons::GLASSES,
        "globe" => &icons::GLOBE,
        "layers" => &icons::LAYERS,
        "map" => &icons::MAP,
        "pencil" => &icons::PENCIL,
        "play" => &icons::PLAY,
        "plus" => &icons::PLUS,
        "refresh" => &icons::REFRESH,
        "repeat" => &icons::REPEAT,
        "scissors" => &icons::SCISSORS,
        "search" => &icons::SEARCH,
        "share" => &icons::SHARE,
        "sparkles" => &icons::SPARKLES,
        "upload" => &icons::UPLOAD,
        "zap" => &icons::ZAP,
        _ => &icons::PACKAGE,
    }
}

/// The themes that come with the program. They run no code, so nothing enables them.
const THEMES: [&str; 3] = [
    include_str!("../../../plugins/kernel/package.json"),
    include_str!("../../../plugins/mist/package.json"),
    include_str!("../../../plugins/paper/package.json"),
];

pub fn theme_files() -> impl Iterator<Item = Sources> {
    let files = |package| Sources::new().with("package.json", package);
    THEMES.into_iter().map(files)
}

pub fn themes() -> Result<Vec<host::Theme>, String> {
    let read = |files| host::Theme::of(&files, language::current()).map_err(|error| error.message);
    theme_files().map(read).collect()
}

/// From now on the interface has the colors of the theme with this id. If it can't, says why.
pub fn use_theme(id: &str) -> Result<(), String> {
    let themes = themes()?;
    let theme = themes.iter().find(|theme| *theme.id == *id);
    let theme = theme.ok_or_else(|| t!("error.no-theme", name = id))?;
    nesso_ui::use_theme(|name, dark| theme.color(name, dark));
    Ok(())
}

/// The names plugins use, so that they follow the theme without knowing it.
fn color(name: &str, dark: bool) -> Option<Color> {
    let c = &theme(dark).c;
    Some(match name {
        "background" => c.bg_base,
        "surface" => c.bg_deep,
        "text" => c.text_base,
        "muted" => c.text_muted,
        "border" => c.border_base,
        "line" => c.border_active,
        "primary" => c.bg_icon_button_contrast,
        _ => return chosen_color(name, dark),
    })
}

/// A view or a section, or why it isn't there.
pub fn draw(
    nesso: &Nesso,
    theme: &'static Theme,
    id: &str,
    label: &str,
    selected: &[String],
) -> Option<El> {
    let Phase::Open(storage) = &nesso.phase else {
        return None;
    };
    let (plugins, project) = (&nesso.plugins, nesso.explorer.open.as_deref());
    let was_stopped = plugins.is_stopped(id);
    let context = Context {
        project,
        selection: selected,
        cut: &clipboard::cut_here(nesso),
        picture: false,
    };
    let drawn = plugins.draw::<Nesso>(id, &context, theme.dark, storage);
    if drawn.is_err() && !was_stopped {
        // The script has started again, so what it drew before in this frame doesn't answer.
        nesso.handle.update(|_, _| {});
    }
    Some(drawn.unwrap_or_else(|problem| {
        let id = id.to_owned();
        let retry = Button::new(t!("plugin.try-again"))
            .on_press(move |nesso: &mut Nesso, _: &mut Tx| nesso.plugins.retry(&id));
        let title = t!("plugin.stopped", name = label);
        empty_state(theme, &title, &problem, Some(retry.build(theme)))
    }))
}

/// What a view of the open project has in its scene, for a picture, or none if it isn't a scene.
pub fn layers(
    nesso: &Nesso,
    theme: &'static Theme,
    view: &View,
) -> Result<Option<Vec<Layer>>, String> {
    let Phase::Open(storage) = &nesso.phase else {
        return Ok(None);
    };
    let context = Context {
        project: nesso.explorer.open.as_deref(),
        picture: true,
        ..Context::default()
    };
    let on_screen = nesso.handlers.borrow().clone();
    let draw = || {
        let plugins = &nesso.plugins;
        plugins.draw::<Nesso>(&view.id, &context, theme.dark, storage)
    };
    let (drawn, layers) = components::scene::layers_of(draw);
    // The buttons of the picture took the place of those on screen.
    nesso.handlers.replace(on_screen);
    drawn
        .map(|_| layers)
        .map_err(|problem| format!("{}: {problem}", view.label))
}

/// Those about what is selected, for the panel.
pub fn sections(nesso: &Nesso, theme: &'static Theme) -> impl Iterator<Item = El> {
    let shown = center::shown(nesso).map(|view| &view.id);
    nesso.plugins.sections().filter_map(move |it| {
        let selected = nesso.details.of_type(&it.record_type);
        let selected: Vec<_> = selected.map(|record| record.id.to_string()).collect();
        let about = !selected.is_empty() && (it.several || selected.len() == 1);
        if !about || it.view.is_some() && it.view.as_ref() != shown {
            return None;
        }
        // One that is closed runs no code.
        let open = !nesso.details.closed.contains(&it.id);
        let content = open.then(|| draw(nesso, theme, &it.id, &it.label, &selected));
        let id = it.id.clone();
        let toggle = move |nesso: &mut Nesso, _: &mut Tx| {
            let closed = &mut nesso.details.closed;
            if !closed.remove(&id) {
                closed.insert(id.clone());
            }
        };
        let content = content.flatten();
        Some(section(theme, &it.id, &it.label, "", open, toggle, content))
    })
}

/// An event of a view or a section.
fn on_event(
    plugin: &str,
    state: &mut dyn Any,
    mut tx: Option<&mut Tx>,
    run: &mut dyn FnMut(Option<&mut Tx>),
) {
    let nesso = state.downcast_mut::<Nesso>().expect("the window's state");
    let Phase::Open(storage) = &nesso.phase else {
        return;
    };
    let run = || run(tx.as_deref_mut());
    let plugins = nesso.plugins.clone();
    let asked = match plugins.event(plugin, storage, run) {
        Ok(asked) => asked,
        Err(problem) => {
            // The rest of a drag would fail too, at every movement.
            nesso.camera.let_go();
            nesso.refused = Some(format!("{plugin}: {problem}"));
            return;
        }
    };
    let changes = !asked.commands.is_empty();
    let run = |storage: &mut Storage, person: &Caller| {
        plugins.run_all(plugin, asked.commands, person, storage)
    };
    if changes && nesso.change(run).is_none() {
        return;
    }
    let Some(select) = asked.select else { return };
    details::select(nesso, select.ids);
    if let Some(tx) = tx.filter(|_| select.rename) {
        details::rename(nesso, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nesso_ui::{PRESETS, text_on};

    #[test]
    fn a_text_is_readable_on_every_preset_in_every_theme() {
        let names = [
            "background",
            "surface",
            "text",
            "muted",
            "border",
            "line",
            "primary",
        ];
        let colors = || [false, true].map(|dark| names.map(|name| color(name, dark).unwrap()));
        let first = colors();
        for id in ["mist", "paper", "kernel"] {
            use_theme(id).unwrap();
            for (name, dark) in PRESETS.iter().flat_map(|it| [(it, false), (it, true)]) {
                // It would be another if it were hard to read.
                let text = text_on(color(name, dark).unwrap());
                assert_eq!(text, theme(dark).c.text_base, "{id}: {name}");
            }
            assert_eq!(colors() == first, id == "kernel", "{id}");
        }
    }

    #[test]
    fn every_icon_of_a_plugin_is_drawn() {
        for name in host::ICONS {
            assert_ne!(icon(Some(name)).name, icon(None).name, "{name}");
        }
    }

    #[test]
    fn a_theme_that_is_not_there_changes_nothing() {
        use_theme("mist").unwrap();
        let before = theme(false).c.bg_base;
        let problem = use_theme("sepia").unwrap_err();
        assert!(problem.contains("sepia"));
        assert_eq!(theme(false).c.bg_base, before);
    }
}
