//! What the person chose on this computer, in `settings.json`.

use crate::{Error, ErrorCode};
use serde_json::{Value as Json, json};
use std::{
    collections::BTreeSet,
    fs, io,
    path::Path,
    sync::{Mutex, PoisonError},
};

const FILE: &str = "settings.json";

/// None is what they haven't chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    /// Its id, which can be of a theme that isn't there.
    pub theme: Option<String>,
    pub dark: Option<bool>,
    /// The id of a language of the interface.
    pub language: Option<String>,
    /// The ids of the plugins turned off. The others are on, so a new one starts on.
    pub off: BTreeSet<String>,
}

impl Choices {
    fn of(settings: &Json) -> Result<Self, Error> {
        let theme = match settings.get("theme") {
            None => None,
            Some(Json::String(id)) => Some(id.clone()),
            Some(_) => {
                let problem = "theme must be the name of one, like \"kernel\"";
                return Err(unreadable(problem));
            }
        };
        let dark = match settings.get("dark") {
            None => None,
            Some(Json::Bool(dark)) => Some(*dark),
            Some(_) => return Err(unreadable("dark must be true or false")),
        };
        let language = match settings.get("language").map(Json::as_str) {
            None => None,
            Some(Some(id @ ("en" | "it"))) => Some(id.into()),
            Some(_) => return Err(unreadable("language must be \"en\" or \"it\"")),
        };
        Ok(Self {
            theme,
            dark,
            language,
            off: off_in(settings)?,
        })
    }
}

fn off_in(settings: &Json) -> Result<BTreeSet<String>, Error> {
    let mut off = BTreeSet::new();
    let wrong = || unreadable("plugins must be like { \"review\": false }");
    let plugins = settings
        .get("plugins")
        .map(|it| it.as_object().ok_or_else(wrong));
    for (id, on) in plugins.transpose()?.into_iter().flatten() {
        if !on.as_bool().ok_or_else(wrong)? {
            off.insert(id.clone());
        }
    }
    Ok(off)
}

pub fn choices(folder: &Path) -> Result<Choices, Error> {
    Choices::of(&read(folder)?)
}

/// [`Choices::off`] alone, whatever is wrong with the other choices.
pub fn off(folder: &Path) -> Result<BTreeSet<String>, Error> {
    off_in(&read(folder)?)
}

/// Sets one of [`Choices`] by its name in the file, or takes it away if it is null. An object does
/// the same with what is in it, and keeps the rest. Returns them all.
pub fn choose(folder: &Path, name: &str, value: Json) -> Result<Choices, Error> {
    change(folder, |settings| {
        Choices::of(settings)?;
        set(settings, name, value);
        Choices::of(settings)
    })
}

fn set(settings: &mut Json, name: &str, value: Json) {
    match value {
        Json::Null => drop(settings.as_object_mut().map(|all| all.remove(name))),
        Json::Object(changes) => {
            let inside = &mut settings[name];
            if inside.is_null() {
                *inside = json!({});
            }
            for (name, value) in changes {
                set(inside, &name, value);
            }
        }
        value => settings[name] = value,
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

/// Changes some of them and keeps the rest. What can't be read stays as it is. Only for who has the
/// document open.
pub fn change<T>(
    folder: &Path,
    change: impl FnOnce(&mut Json) -> Result<T, Error>,
) -> Result<T, Error> {
    // Two together would lose what the first one wrote.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let mut settings = read(folder)?;
    let changed = change(&mut settings)?;
    // Under another name first, so stopping halfway leaves the last ones whole.
    let part = folder.join("settings.json.part");
    fs::write(&part, format!("{settings:#}\n"))?;
    fs::rename(part, folder.join(FILE))?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{Access, allow};
    use crate::storage::tests::Folder;
    use std::thread;

    #[test]
    fn a_choice_keeps_everything_else() {
        let folder = Folder::new();
        assert_eq!(choices(&folder.0), Ok(Choices::default()));
        let text = r#"{ "agents": { "claude": "read" }, "theme": "mist", "later": [1] }"#;
        fs::write(folder.0.join(FILE), text).unwrap();
        choose(&folder.0, "dark", json!(true)).unwrap();
        choose(&folder.0, "language", json!("it")).unwrap();
        choose(&folder.0, "theme", Json::Null).unwrap();
        for (plugin, on) in [
            ("maps", Json::Null),
            ("maps", json!(false)),
            ("review", json!(false)),
            ("maps", Json::Null),
        ] {
            choose(&folder.0, "plugins", json!({ plugin: on })).unwrap();
        }
        allow(&folder.0, "codex", Access::Edit).unwrap();
        let expected = json!({
            "agents": { "claude": "read", "codex": "edit" },
            "dark": true,
            "language": "it",
            "later": [1],
            "plugins": { "review": false },
        });
        assert_eq!(read(&folder.0), Ok(expected));
        let expected = Choices {
            theme: None,
            dark: Some(true),
            language: Some("it".into()),
            off: ["review".to_owned()].into(),
        };
        assert_eq!(choices(&folder.0), Ok(expected));
    }

    #[test]
    fn what_cannot_be_read_is_never_overwritten() {
        let folder = Folder::new();
        for wrong in [
            "{ theme",
            "[]",
            r#"{ "theme": true }"#,
            r#"{ "dark": "yes" }"#,
            r#"{ "language": "fr" }"#,
            r#"{ "plugins": ["maps"] }"#,
            r#"{ "plugins": { "maps": "off" } }"#,
        ] {
            fs::write(folder.0.join(FILE), wrong).unwrap();
            let code = |error: Error| error.code;
            let refused = Some(ErrorCode::InvalidSettings);
            assert_eq!(choices(&folder.0).map_err(code).err(), refused, "{wrong}");
            let chosen = choose(&folder.0, "theme", json!("mist"));
            assert_eq!(chosen.map_err(code).err(), refused, "{wrong}");
            assert_eq!(fs::read_to_string(folder.0.join(FILE)).unwrap(), wrong);
        }
    }

    #[test]
    fn choices_made_together_are_all_kept() {
        let folder = Folder::new();
        let names: Vec<_> = (0..20).map(|n| format!("agent-{n}")).collect();
        thread::scope(|scope| {
            for name in &names {
                scope.spawn(|| allow(&folder.0, name, Access::Read).unwrap());
            }
        });
        assert_eq!(
            read(&folder.0).unwrap()["agents"]
                .as_object()
                .unwrap()
                .len(),
            20
        );
    }
}
