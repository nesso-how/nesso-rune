//! The texts of the interface, in the language of the person. They are in `languages`, by key:
//! [`t!`](crate::t) and [`plural!`](crate::plural) find them, and an unknown key doesn't compile.

use rune::Label;
use rune_i18n::{DateSkeleton, I18n, RelativeNumeric, RelativeUnit, TimeZone};

pub use rune_i18n::{Key, PluralKey, system_languages};

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

/// English until [`choose`].
pub static TEXTS: I18n = I18n::new(&CATALOG);

/// The text with this key: `t!("delete")`, or `t!("create-name", name = query)` to fill `{{name}}`.
#[macro_export]
macro_rules! t {
    ($key:literal) => {{
        const KEY: $crate::language::Key =
            $crate::language::Key::named($crate::language::KEYS, $key);
        $crate::language::TEXTS.text(KEY)
    }};
    ($key:literal, $($name:ident = $value:expr),+) => {{
        const KEY: $crate::language::Key =
            $crate::language::Key::named($crate::language::KEYS, $key);
        $crate::language::TEXTS.format(KEY, &[$((stringify!($name), &$value)),+])
    }};
}

/// The text for this many, which fill `{{count}}`: `plural!("count.concepts", 3)`.
#[macro_export]
macro_rules! plural {
    ($key:literal, $count:expr) => {{
        const KEY: $crate::language::PluralKey =
            $crate::language::PluralKey::named($crate::language::PLURALS, $key);
        $crate::language::TEXTS.plural_format(KEY, $count as u64, &[])
    }};
}

/// Speaks the first of these languages that Nesso has, or English. If the window is open, its menus
/// have to be set again.
pub fn choose(languages: &[String]) {
    let language = TEXTS.negotiate(languages.iter().map(String::as_str));
    TEXTS.set_locale(language);
    rune::labels::set_locale(TEXTS.info().tag());
    rune::set_labels(label);
}

/// The one that [`choose`] would speak, like `en`.
pub fn first_of(languages: &[String]) -> &'static str {
    let language = TEXTS.negotiate(languages.iter().map(String::as_str));
    CATALOG.locales()[language].id()
}

/// The one the texts are in, like `en`.
pub fn current() -> &'static str {
    TEXTS.info().id()
}

/// These as one text, like "a and b".
pub fn list(items: &[String]) -> String {
    TEXTS.list(items)
}

/// A moment, on the person's clock.
pub fn date(at: i64) -> String {
    format!("{}, {}", day(at), time(at))
}

/// The same for a moment not long before `now`: "today, 9:15 AM".
pub fn recent(at: i64, now: i64) -> String {
    let day_ms = 86_400_000;
    match (0..2).find(|ago| day(now - ago * day_ms) == day(at)) {
        Some(ago) => {
            let day = TEXTS.relative(-ago, RelativeUnit::Day, RelativeNumeric::Auto);
            format!("{day}, {}", time(at))
        }
        None => date(at),
    }
}

/// Without the time.
pub fn day(at: i64) -> String {
    TEXTS.date(at, DateSkeleton::YMMMMd, TimeZone::Local)
}

fn time(at: i64) -> String {
    TEXTS.time(at, DateSkeleton::Jm, TimeZone::Local)
}

/// What Rune itself writes, mostly in the menus of the system and of the fields.
fn label(label: Label) -> Option<String> {
    let text = match label {
        Label::About(app) => return Some(t!("system.about", app = app)),
        Label::Hide(app) => return Some(t!("system.hide", app = app)),
        Label::Quit(app) => return Some(t!("system.quit", app = app)),
        Label::Menu("Edit") => t!("system.edit"),
        Label::Menu("View") => t!("system.view"),
        Label::Menu("Window") => t!("system.window"),
        Label::Cut => t!("cut"),
        Label::Copy => t!("copy"),
        Label::Paste => t!("paste"),
        Label::Undo => t!("undo"),
        Label::Redo => t!("redo"),
        Label::Cancel => t!("cancel"),
        Label::Search(None) => t!("search"),
        Label::SelectAll => t!("system.select-all"),
        Label::StartDictation => t!("system.dictation"),
        Label::EmojiAndSymbols => t!("system.emoji"),
        Label::SpellingAndGrammar => t!("system.spelling"),
        Label::CheckSpellingWhileTyping => t!("system.check-spelling"),
        Label::Spellcheck => t!("system.spellcheck"),
        Label::LearnSpelling => t!("system.learn-spelling"),
        Label::NoGuesses => t!("system.no-guesses"),
        Label::Substitutions => t!("system.substitutions"),
        Label::SmartQuotes => t!("system.smart-quotes"),
        Label::SmartDashes => t!("system.smart-dashes"),
        Label::TextReplacement => t!("system.text-replacement"),
        Label::Services => t!("system.services"),
        Label::HideOthers => t!("system.hide-others"),
        Label::ShowAll => t!("system.show-all"),
        Label::Minimize => t!("system.minimize"),
        Label::Maximize => t!("system.maximize"),
        Label::Restore => t!("system.restore"),
        Label::Zoom => t!("system.zoom"),
        Label::Close => t!("system.close"),
        Label::BringAllToFront => t!("system.front"),
        Label::OpenLink => t!("system.open-link"),
        Label::CopyLink => t!("system.copy-link"),
        Label::Clear => t!("system.clear"),
        Label::Loading => t!("system.loading"),
        Label::ContextMenu => t!("system.context-menu"),
        _ => return None,
    };
    Some(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;

    fn placeholders(text: &str) -> BTreeSet<&str> {
        let parts = text.split("{{").skip(1);
        parts
            .filter_map(|part| Some(part.split_once("}}")?.0))
            .collect()
    }

    #[test]
    fn a_recent_date_says_today_and_yesterday() {
        let hour = 3_600_000;
        // About noon in the zone of this computer, whichever it is.
        let mut hours = (0..24).map(|i| 1_797_930_000_000 + i * hour);
        let noon = hours.find(|at| day(at - 11 * hour) == day(at + 11 * hour));
        let noon = noon.expect("one of them is");
        assert!(recent(noon - hour, noon).starts_with("today, "));
        assert!(recent(noon - 24 * hour, noon).starts_with("yesterday, "));
        assert_eq!(recent(noon - 48 * hour, noon), date(noon - 48 * hour));
    }

    /// Reads the files, because the catalog hides a missing text behind the English one.
    #[test]
    fn every_language_has_the_texts_of_english() {
        let read = |id: &str| -> BTreeMap<String, String> {
            let text = fs::read_to_string(format!("languages/nesso/{id}.json"));
            serde_json::from_str(&text.expect("it is listed")).expect("it is a map of texts")
        };
        let english = read("en");
        for language in CATALOG.locales() {
            let id = language.id();
            let texts = read(id);
            for (key, text) in &english {
                // Which forms a plural has depends on the language, but all have `other`.
                let form = key.strip_suffix(".one");
                if form.is_some_and(|base| PLURALS.contains(&base)) {
                    continue;
                }
                let translated = texts.get(key);
                let translated = translated.unwrap_or_else(|| panic!("{id} has no {key}"));
                assert_eq!(placeholders(translated), placeholders(text), "{id}: {key}");
            }
            for (key, text) in &texts {
                let base = key.rsplit_once('.').map(|(base, _)| base);
                let base = base.filter(|base| PLURALS.contains(base));
                let of = base.map_or(key.clone(), |base| format!("{base}.other"));
                let of = english.get(&of);
                let of = of.unwrap_or_else(|| panic!("{id} has {key}, which English doesn't"));
                assert!(
                    placeholders(text).is_subset(&placeholders(of)),
                    "{id}: {key}"
                );
            }
        }
    }
}
