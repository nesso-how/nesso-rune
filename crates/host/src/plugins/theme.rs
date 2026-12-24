//! A theme: a plugin that is only data, the colors of the interface.

use super::manifest::{Manifest, label, object, only};
use crate::{Error, ErrorCode, Sources};
use nesso_core::Name;
use rune::{Color, color::hex};
use serde_json::{Map, Value as Json};
use std::collections::BTreeMap;

/// All a theme declares, light and dark; the interface derives the others. They are also the names
/// that plugins use.
const COLORS: [&str; 7] = [
    "background",
    "border",
    "line",
    "muted",
    "primary",
    "surface",
    "text",
];

/// The least contrast of a text, from WCAG.
const READABLE: f32 = 4.5;

pub struct Theme {
    pub id: Name,
    pub label: String,
    /// Light and dark.
    colors: [Colors; 2],
}

type Colors = BTreeMap<&'static str, Color>;

impl Theme {
    /// The one that the plugin with these files is.
    pub fn of(files: &Sources, language: &str) -> Result<Self, Error> {
        let theme = Manifest::of(files, language)?.theme;
        theme.ok_or_else(|| {
            let problem = "The plugin isn't a theme; declare its colors in nesso.theme";
            Error::new(ErrorCode::InvalidPlugin, problem)
        })
    }

    /// The one with this name, such as `background`.
    pub fn color(&self, name: &str, dark: bool) -> Color {
        self.colors[usize::from(dark)][name]
    }

    pub(super) fn read(
        id: &str,
        nesso: &Map<String, Json>,
        language: &str,
    ) -> Result<Self, String> {
        let mut others = nesso.keys().map(String::as_str);
        if let Some(other) = others.find(|name| !["api", "id", "theme"].contains(name)) {
            return Err(format!(
                "remove nesso.{other}, or move it to another plugin: a theme is only data"
            ));
        }
        let theme = object("nesso.theme", nesso.get("theme"))?;
        only("nesso.theme", &theme, &["dark", "label", "light"])?;
        Ok(Self {
            id: id.into(),
            label: label("nesso.theme", &theme, language)?,
            colors: [colors("light", &theme)?, colors("dark", &theme)?],
        })
    }
}

fn colors(variant: &str, theme: &Map<String, Json>) -> Result<Colors, String> {
    let at = format!("nesso.theme.{variant}");
    let declared = object(&at, theme.get(variant))?;
    only(&at, &declared, &COLORS)?;
    let read = |name| {
        let code = declared.get(name).and_then(Json::as_str);
        let color = code.filter(|code| code.len() == 7).and_then(hex);
        let color =
            color.ok_or_else(|| format!("{at}.{name} must be a color, like \"#2f3237\""))?;
        Ok((name, color))
    };
    let colors: Colors = COLORS
        .into_iter()
        .map(read)
        .collect::<Result<_, String>>()?;
    // Rune tells a dark theme by its text being lighter than its background.
    let (to, other) = if variant == "dark" {
        ("lighter", "darker")
    } else {
        ("darker", "lighter")
    };
    for text in ["text", "muted"] {
        for under in ["background", "surface"] {
            let [ink, fill] = [text, under].map(|name| colors[name].luminance() + 0.05);
            let found = if variant == "dark" {
                ink / fill
            } else {
                fill / ink
            };
            if found < 1.0 {
                return Err(format!(
                    "{at}.{text} must be {to} than {under}; are light and dark swapped?"
                ));
            }
            if found < READABLE {
                // Rounded down, or 4.499 would be 4.5 too.
                let found = (found * 100.0).floor() / 100.0;
                return Err(format!(
                    "{at}.{text} is hard to read on {under}: the contrast is {found}:1 and has to \
                     be at least {READABLE}:1; make it {to}, or {under} {other}"
                ));
            }
        }
    }
    Ok(colors)
}
