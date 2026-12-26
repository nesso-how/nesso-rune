//! The settings, where every choice applies as soon as it is saved.

mod agents;
mod plugins;

use crate::{
    backups, commands, details, explorer,
    messages::{About, explain},
    news,
    plugins::{bundled, themes, use_theme},
    sync, updates,
    window::{Nesso, Phase},
    zoom,
};
use nesso_host::{Choices, Error, choices, choose as write, chosen_plugins, storage::Problems};
use nesso_ui::components::logo::logo;
use nesso_ui::components::select::{SelectState, select};
use nesso_ui::components::settings::{Pages, heading, outside_link, rows, setting, settings};
use nesso_ui::components::tabs::options;
use nesso_ui::components::theme_cards::{ThemeCard, theme_cards};
use nesso_ui::{Theme, icons, language, t};
use rune::{ColorScheme, El, Icon, MenuItem, Tx, col, el, text};
use serde_json::{Value as Json, json};
use std::{collections::VecDeque, mem, path::Path};

/// What opens them.
pub const KEY: &str = "settings";
/// The key of their dialog.
pub const DIALOG: &str = "settings-dialog";
pub const SYNC: usize = 3;

#[derive(Default)]
pub struct Settings {
    pub choices: Choices,
    /// Of the system, for who hasn't chosen one.
    languages: Vec<String>,
    /// The one shown in the dialog, or none if it is closed.
    pub page: Option<usize>,
    menu: SelectState,
    /// To save one after the other. The first is being saved.
    pub saving: VecDeque<Choice>,
}

/// By its name in the file, with its value, and what to do once it is saved, or if it can't be.
pub struct Choice {
    name: &'static str,
    value: Json,
    then: Then,
}

type Then = Box<dyn FnOnce(&mut Nesso, Result<(), Error>, &mut Tx)>;

impl Settings {
    pub fn new(choices: Choices, languages: Vec<String>) -> Self {
        Self {
            choices,
            languages,
            ..Self::default()
        }
    }

    pub fn use_language(&self) {
        let chosen = self.choices.language.iter();
        language::choose(&chosen.chain(&self.languages).cloned().collect::<Vec<_>>());
    }

    /// If it can't, says why.
    pub fn use_theme(&self) -> Result<(), String> {
        use_theme(self.theme())
    }

    fn theme(&self) -> &str {
        self.choices.theme.as_deref().unwrap_or("kernel")
    }

    /// Also for what the system draws, such as menus and the file chooser.
    pub fn color_scheme(&self) -> ColorScheme {
        match self.choices.dark {
            None => ColorScheme::System,
            Some(false) => ColorScheme::Light,
            Some(true) => ColorScheme::Dark,
        }
    }
}

pub fn open(nesso: &mut Nesso, _: &mut Tx) {
    if matches!(nesso.phase, Phase::Open(_)) && !nesso.has_dialog() {
        nesso.settings.page = Some(0);
    }
}

/// What the app adds to the menus of the system.
pub fn menu() -> impl Iterator<Item = MenuItem<Nesso>> {
    let keys = "mod+,".parse().expect("the shortcut is written here");
    let settings = MenuItem::new(t!("settings.menu"), open).key_equivalent(keys);
    [settings].into_iter().chain(zoom::menu())
}

/// If something is wrong, says what, and only what they say about plugins is kept, if it can be read.
/// The person may have turned updates off, so they are.
pub fn read(folder: &Path) -> (Choices, Option<Error>) {
    match choices(folder) {
        Ok(choices) => (choices, None),
        Err(error) => {
            let mut choices = chosen_plugins(folder).unwrap_or_default();
            choices.updates = Some(false);
            (choices, Some(error))
        }
    }
}

pub fn choose(nesso: &mut Nesso, name: &'static str, value: Json) {
    choose_and(nesso, name, value, |_, _, _| {});
}

pub fn choose_and(
    nesso: &mut Nesso,
    name: &'static str,
    value: Json,
    then: impl FnOnce(&mut Nesso, Result<(), Error>, &mut Tx) + 'static,
) {
    let then = Box::new(then);
    let saving = &mut nesso.settings.saving;
    saving.push_back(Choice { name, value, then });
    if nesso.settings.saving.len() == 1 {
        save(nesso);
    }
}

fn save(nesso: &Nesso) {
    let Some(Choice { name, value, .. }) = nesso.settings.saving.front() else {
        return;
    };
    let (name, value) = (*name, value.clone());
    let folder = nesso.data_folder();
    nesso.work("save settings", move || write(&folder, name, value), saved);
}

fn saved(nesso: &mut Nesso, choices: Result<Choices, Error>, tx: &mut Tx) {
    let choice = nesso.settings.saving.pop_front();
    let saved = choices.map(|choices| apply(nesso, choices, tx));
    if let Err(error) = &saved {
        nesso.refused = Some(explain(error, About::Document));
    }
    save(nesso);
    if let Some(choice) = choice {
        (choice.then)(nesso, saved, tx);
    }
}

fn apply(nesso: &mut Nesso, choices: Choices, tx: &mut Tx) {
    let before = mem::replace(&mut nesso.settings.choices, choices);
    let now = &nesso.settings;
    let folders = &now.choices.folders;
    // One added is loaded by the command that asked for it.
    let forgotten = before.folders.keys().any(|id| !folders.contains_key(id));
    nesso.folders.files.retain(|id, _| folders.contains_key(id));
    let new_plugins =
        before.language != now.choices.language || before.off != now.choices.off || forgotten;
    nesso.handle.set_color_scheme(now.color_scheme());
    nesso.refused = None;
    nesso.updates.set_automatic(now.choices.updates);
    if before.theme != now.choices.theme {
        nesso.refused = now.use_theme().err();
        nesso.plugins.redraw();
    }
    if new_plugins {
        // It could be of a plugin turned off.
        commands::handle(nesso, commands::Event::Close, tx);
        // Showing the document again would lose it.
        explorer::finish_rename(nesso);
        nesso.settings.use_language();
        // Where there are no menus, there is nothing to translate.
        nesso.handle.set_menu(menu()).ok();
        nesso.enable_plugins(bundled());
        details::show_changes(nesso);
    }
}

/// What is on it, one thing under the other.
type Page = fn(&Nesso, &'static Theme, &mut Vec<El>) -> El;

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let Some(shown) = nesso.settings.page else {
        return;
    };
    let pages: [(&'static Icon, &str, Page); 6] = [
        (&icons::SLIDERS, t!("settings.general"), general),
        (&icons::PACKAGE, t!("settings.plugins"), plugins::page),
        (&icons::HISTORY, t!("settings.backups"), backups::view),
        (&icons::REFRESH, t!("settings.sync"), sync::view),
        (&icons::TERMINAL, t!("settings.agents"), agents::page),
        (&icons::INFO, t!("settings.about"), about),
    ];
    let mut lists = Vec::new();
    let content = pages[shown].2(nesso, theme, &mut lists);
    // These messages stay over it, so what is under them must be able to scroll out.
    let covered = nesso.problems != Problems::default() || sync::has_notice(nesso);
    let content = content.gap(24.0).children(covered.then(|| el().h(136.0)));
    let pages = Pages {
        key: DIALOG,
        title: t!("settings"),
        names: &pages.map(|(icon, name, _)| (icon, name)),
        shown,
        close: t!("system.close"),
    };
    let choose = |nesso: &mut Nesso, page| {
        nesso.settings.page = Some(page);
        // These pages show what is on disk now.
        crate::agents::show(nesso);
        let show = |nesso: &mut Nesso, tx: &mut Tx| {
            backups::handle(nesso, backups::Event::Open, tx);
        };
        nesso.handle.update(show);
    };
    let close = |nesso: &mut Nesso, _: &mut Tx| nesso.settings.page = None;
    settings(theme, &pages, choose, close, content)
        .open(true)
        .focus_return(KEY)
        .build(theme, overlays);
    overlays.append(&mut lists);
}

fn general(nesso: &Nesso, theme: &'static Theme, lists: &mut Vec<El>) -> El {
    let Settings { choices, .. } = &nesso.settings;
    // They come with the program, and a test reads them.
    let themes = themes().unwrap_or_default();
    let colors: Vec<_> = themes
        .iter()
        .map(|it| |name: &str| it.color(name, theme.dark))
        .collect();
    let cards = themes.iter().zip(&colors).map(|(it, color)| ThemeCard {
        id: &it.id,
        name: &it.label,
        color,
    });
    let cards = theme_cards(
        theme,
        t!("settings.theme"),
        &cards.collect::<Vec<_>>(),
        nesso.settings.theme(),
        |nesso, id, _| choose(nesso, "theme", json!(id)),
    );

    let appearances = [
        t!("settings.system"),
        t!("settings.light"),
        t!("settings.dark"),
    ];
    let name = t!("settings.appearance");
    let appearance = options(
        theme,
        name,
        &appearances.map(str::to_owned),
        choices.dark.map_or(0, |dark| 1 + usize::from(dark)),
        |nesso, i, _| {
            choose(
                nesso,
                "dark",
                [Json::Null, json!(false), json!(true)][i].clone(),
            )
        },
    );
    let appearance = setting(theme, name, appearance);

    let system = match language::first_of(&nesso.settings.languages) {
        "it" => t!("settings.system-italian"),
        _ => t!("settings.system-english"),
    };
    let name = t!("settings.language");
    let languages = [("", system), ("en", "English"), ("it", "Italiano")];
    let languages = select(
        "language",
        name,
        &languages.map(|(id, name)| (id, name.to_owned())),
        choices.language.as_deref().unwrap_or_default(),
        &nesso.settings.menu,
        |nesso: &mut Nesso| &mut nesso.settings.menu,
    );
    let languages = languages.on_choose(|nesso, id, _| {
        let id = Some(id).filter(|id| !id.is_empty());
        choose(nesso, "language", json!(id));
    });
    let languages = setting(theme, name, languages.build(theme, lists));

    let title = heading(theme, t!("settings.general"));
    let rows = rows(theme, [appearance, languages]);
    col().children([title, cards, rows])
}

fn about(nesso: &Nesso, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let link = |name, place, url| {
        outside_link(theme, name, place, move |_: &mut Nesso, tx| {
            tx.open_url(url).expect("the link is written here");
        })
    };
    let repo = "https://github.com/nesso-how/nesso-rune";
    let license = "https://github.com/nesso-how/nesso-rune/blob/main/LICENSE";
    let links = [
        link(t!("settings.website"), "nesso.how", "https://nesso.how"),
        link("GitHub", "nesso-how/nesso-rune", repo),
        link(t!("settings.license"), "MIT", license),
    ];
    let line = |line: String| text(line).font(theme.ty.ui).wrap();
    let version = t!("settings.version", version = news::VERSION);
    let version = line(version).color(theme.c.text_muted);
    let what = line(t!("settings.what").into()).color(theme.c.text_base);
    let title = col().gap(8.0).children([logo(theme), version]);
    let updates = updates::rows(nesso, theme)
        .into_iter()
        .chain([news::row(theme)]);
    let updates = rows(theme, updates);
    col().children([title, what, updates, rows(theme, links)])
}
