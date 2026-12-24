//! What the person chose on this computer, in `settings.json`.

use crate::{Error, ErrorCode};
use serde_json::{Value as Json, json};
use std::{fs, io, path::Path};

const FILE: &str = "settings.json";

/// The id of the theme the person chose, if they did.
pub fn chosen_theme(folder: &Path) -> Result<Option<String>, Error> {
    match read(folder)?.get("theme") {
        None => Ok(None),
        Some(Json::String(id)) => Ok(Some(id.clone())),
        Some(_) => Err(unreadable("theme must be the name of one, like \"kernel\"")),
    }
}

/// An object, whose `agents` is one too if it is there.
pub fn read(folder: &Path) -> Result<Json, Error> {
    let text = match fs::read(folder.join(FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(json!({})),
        text => text?,
    };
    let settings: Json =
        serde_json::from_slice(&text).map_err(|error| unreadable(&error.to_string()))?;
    if !settings.is_object() {
        return Err(unreadable("they must be an object"));
    }
    if settings.get("agents").is_some_and(|it| !it.is_object()) {
        return Err(unreadable("agents must be an object"));
    }
    Ok(settings)
}

pub fn unreadable(reason: &str) -> Error {
    Error::because(ErrorCode::InvalidSettings, reason, |reason| {
        format!("Nesso's settings can't be read ({reason}); ask the person to correct them")
    })
}

/// Only for who has the document open.
pub fn write(folder: &Path, settings: &Json) -> Result<(), Error> {
    // Under another name first, so stopping halfway leaves the last ones whole.
    let part = folder.join("settings.json.part");
    fs::write(&part, format!("{settings:#}\n"))?;
    Ok(fs::rename(part, folder.join(FILE))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::Folder;

    #[test]
    fn a_theme_is_chosen_by_name() {
        let folder = Folder::new();
        let chosen = |settings: &str| {
            fs::write(folder.0.join(FILE), settings).unwrap();
            chosen_theme(&folder.0).map_err(|error| error.code)
        };
        assert_eq!(chosen("{}"), Ok(None));
        assert_eq!(chosen(r#"{ "theme": "mist" }"#), Ok(Some("mist".into())));
        for wrong in [r#"{ "theme": true }"#, "{ theme"] {
            assert_eq!(chosen(wrong), Err(ErrorCode::InvalidSettings), "{wrong}");
        }
    }
}
