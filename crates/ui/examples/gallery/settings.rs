//! The settings, and what sets them.

use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::select::{SelectState, select};
use nesso_ui::components::settings::{
    Pages, heading, outside_link, problem, rows, setting, setting_with, settings,
};
use nesso_ui::components::switch::switch;
use nesso_ui::components::tabs::options;
use nesso_ui::components::theme_cards::{ThemeCard, theme_cards};
use nesso_ui::{Theme, icons};
use rune::{Color, El, Tx, col, row};

use crate::Gallery;

#[derive(Default)]
pub struct Settings {
    pub page: usize,
    pub menu: SelectState,
    card: usize,
    appearance: usize,
    language: usize,
    pub is_off: [bool; 2],
}

const NAMES: [&str; 3] = ["This one", "Inverted", "Plain"];
const LANGUAGES: [&str; 3] = ["System (English)", "English", "Italiano"];

/// Made of the colors of the theme in use, because the others are plugins.
pub fn cards(g: &Gallery, theme: &'static Theme) -> El {
    let c = &theme.c;
    let own = |name: &str| match name {
        "background" => c.bg_base,
        "surface" => c.bg_deep,
        "text" => c.text_base,
        "muted" => c.text_muted,
        "border" => c.border_base,
        "line" => c.border_active,
        _ => c.bg_icon_button_contrast,
    };
    let inverted = |name: &str| match name {
        "background" | "surface" => c.text_base,
        _ => c.bg_base,
    };
    let plain = |name: &str| {
        if name == "surface" {
            c.bg_base
        } else {
            own(name)
        }
    };
    let colors: [&dyn Fn(&str) -> Color; 3] = [&own, &inverted, &plain];
    let cards = [0, 1, 2].map(|i| ThemeCard {
        id: NAMES[i],
        name: NAMES[i],
        color: colors[i],
    });
    let choose = |g: &mut Gallery, id: &str, _: &mut Tx| {
        g.settings.card = NAMES
            .iter()
            .position(|name| *name == id)
            .unwrap_or_default();
    };
    theme_cards(theme, "Theme", &cards, NAMES[g.settings.card], choose)
}

pub fn appearance(g: &Gallery, theme: &'static Theme) -> El {
    let names = ["System", "Light", "Dark"].map(String::from);
    let choose = |g: &mut Gallery, i, _: &mut Tx| g.settings.appearance = i;
    options(theme, "Appearance", &names, g.settings.appearance, choose)
}

pub fn selects(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let options = LANGUAGES.map(|name| (name, name.to_owned()));
    let select = select(
        "language",
        "Language",
        &options,
        LANGUAGES[g.settings.language],
        &g.settings.menu,
        |g: &mut Gallery| &mut g.settings.menu,
    );
    let select = select.on_choose(|g: &mut Gallery, id, _| {
        let chosen = LANGUAGES.iter().position(|name| *name == id);
        g.settings.language = chosen.unwrap_or_default();
    });
    row().child(select.build(theme, overlays))
}

pub fn switches(g: &Gallery, theme: &'static Theme) -> El {
    let does = "What it does, in a line that goes on under itself when there isn't enough room";
    let lines = [("Review", does), ("Maps", "A map for each project")];
    let lines = lines.into_iter().enumerate().map(|(i, (name, does))| {
        let toggle = move |g: &mut Gallery, _: &mut Tx| g.settings.is_off[i] ^= true;
        let switch = switch(theme, name, !g.settings.is_off[i], toggle);
        setting_with(theme, name, does, switch)
    });
    col().w(360.0).child(rows(theme, lines))
}

pub fn view(g: &Gallery, theme: &'static Theme, overlays: &mut Vec<El>) -> El {
    let mut lists = Vec::new();
    let content = if g.settings.page == 0 {
        let lines = [
            setting(theme, "Appearance", appearance(g, theme)),
            setting(theme, "Language", selects(g, theme, &mut lists)),
        ];
        let title = heading(theme, "General");
        let gap = col().gap(24.0).child(title);
        let why = "The disk is full";
        let problem = problem(theme, "That didn't work", why, |_: &mut Gallery| {});
        gap.children([cards(g, theme), rows(theme, lines), problem])
    } else {
        let link = |name, place| outside_link(theme, name, place, |_: &mut Gallery, _| {});
        let links = [link("Website", "example.com"), link("License", "MIT")];
        let gap = col().gap(24.0).child(heading(theme, "About"));
        gap.child(rows(theme, links))
    };
    let pages = Pages {
        key: "settings",
        title: "Settings",
        names: &[(&icons::SLIDERS, "General"), (&icons::INFO, "About")],
        shown: g.settings.page,
        close: "Close",
    };
    let choose = |g: &mut Gallery, page| g.settings.page = page;
    let close = |g: &mut Gallery, _: &mut Tx| g.message = false;
    settings(theme, &pages, choose, close, content)
        .open(g.message)
        .focus_return("open-settings")
        .build(theme, overlays);
    overlays.append(&mut lists);
    let button = Button::new("Settings").variant(ButtonVariant::Outline);
    let button = button.on_press(|g: &mut Gallery| g.message = true);
    row().child(button.build(theme).key("open-settings"))
}
