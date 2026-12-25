//! What changed in each version, for who uses the app. The texts are in `news`, the newest first.

use crate::window::Nesso;
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::dialog::dialog;
use nesso_ui::components::note_view::note_view;
use nesso_ui::components::settings::setting_with;
use nesso_ui::components::toast::{Toast, Tone, toast};
use nesso_ui::{Theme, language, t};
use rune::{El, ScrollSpec, col};
use serde_json::Value as Json;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub struct News {
    pub is_open: bool,
    /// The app was another version the last time, and the person hasn't been told.
    pub is_new: bool,
}

impl News {
    /// `window` is what it remembers: nothing, the first time.
    pub fn since(window: &Json) -> Self {
        Self {
            is_open: false,
            is_new: !window.is_null() && window["version"] != VERSION,
        }
    }
}

fn texts(language: &str) -> &'static str {
    match language {
        "it" => include_str!("../news/it.md"),
        _ => include_str!("../news/en.md"),
    }
}

fn button(label: &str) -> Button {
    let open = |nesso: &mut Nesso| {
        nesso.news = News {
            is_open: true,
            is_new: false,
        };
    };
    let button = Button::new(label).variant(ButtonVariant::Outline);
    button.on_press(open)
}

pub fn notice(nesso: &Nesso, theme: &'static Theme) -> Option<Toast> {
    if !nesso.news.is_new {
        return None;
    }
    let said = t!("news.updated", version = VERSION);
    let toast = toast(theme, "news", Tone::Info, &said, None, [button(t!("news"))]);
    Some(toast.on_close(|nesso: &mut Nesso| nesso.news.is_new = false))
}

pub fn row(theme: &'static Theme) -> El {
    let show = button(t!("news.show")).build(theme);
    setting_with(theme, t!("news"), t!("news.what"), show)
}

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    if !nesso.news.is_open {
        return;
    }
    let close = |nesso: &mut Nesso| nesso.news.is_open = false;
    let button = Button::new(t!("system.close")).variant(ButtonVariant::Outline);
    let texts = note_view::<Nesso>(theme, texts(language::current()));
    let texts = col().w_full().shrink().min_h(0.0).max_h(400.0).child(texts);
    let texts = texts.scroll(ScrollSpec::default());
    let button = button.on_press(close).build(theme);
    dialog("news-dialog", t!("news"), texts, [button])
        .open(true)
        .on_close(close)
        .build(theme, overlays);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release takes its notes from here.
    #[test]
    fn every_language_tells_every_version_up_to_this_one() {
        let versions = |language| {
            let titles = texts(language)
                .lines()
                .filter_map(|it| it.strip_prefix("### "));
            let versions = titles.map(|it| it.split(" · ").next().unwrap());
            versions.collect::<Vec<_>>()
        };
        assert_eq!(versions("en")[0], VERSION);
        assert_eq!(versions("it"), versions("en"));
    }
}
