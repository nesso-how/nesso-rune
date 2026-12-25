//! What the person chose on this computer, in `settings.json`.

use crate::{Error, ErrorCode, plugins::Agreed};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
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
    /// Whether to look for new versions of the app. None does.
    pub updates: Option<bool>,
    /// The ids of the plugins turned off. The others are on, so a new one starts on.
    pub off: BTreeSet<String>,
    /// The plugins in a folder that the person agreed to, by id, also those turned off.
    pub folders: BTreeMap<String, Agreed>,
    /// The folder for the backups of this document alone, in the one the person chose.
    pub backups: Option<PathBuf>,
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
        let on_or_off = |name| match settings.get(name) {
            None => Ok(None),
            Some(Json::Bool(on)) => Ok(Some(*on)),
            Some(_) => Err(unreadable(&format!("{name} must be true or false"))),
        };
        let language = match settings.get("language").map(Json::as_str) {
            None => None,
            Some(Some(id @ ("en" | "it"))) => Some(id.into()),
            Some(_) => return Err(unreadable("language must be \"en\" or \"it\"")),
        };
        let (plugins, wrong) = plugins_in(settings)?;
        if let Some(wrong) = wrong {
            return Err(wrong);
        }
        Ok(Self {
            theme,
            dark: on_or_off("dark")?,
            language,
            updates: on_or_off("updates")?,
            backups: backups_in(settings)?,
            ..plugins
        })
    }
}

/// Only [`Choices::off`] and [`Choices::folders`], with the first plugin of which it isn't clear what
/// the person chose. Each of those is off.
fn plugins_in(settings: &Json) -> Result<(Choices, Option<Error>), Error> {
    let (mut choices, mut wrong) = (Choices::default(), None);
    let plugins = settings.get("plugins").map(|plugins| {
        let problem = "plugins must be like { \"review\": false }";
        plugins.as_object().ok_or_else(|| unreadable(problem))
    });
    for (id, chosen) in plugins.transpose()?.into_iter().flatten() {
        let is_on = match chosen {
            Json::Object(parts) => {
                let known = ["folder", "on", "read", "write"];
                let on = parts.get("on").map_or(Some(true), Json::as_bool);
                let on = on.filter(|_| parts.keys().all(|part| known.contains(&&**part)));
                on.zip(Agreed::from_json(chosen)).map(|(on, agreed)| {
                    choices.folders.insert(id.clone(), agreed);
                    on
                })
            }
            on => on.as_bool(),
        };
        if is_on.is_none() && wrong.is_none() {
            let problem = format!(
                "plugins.{id} must be true, false, or like {{ \"folder\": \"/full/path\", \"read\": \
                 [\"concept\"], \"write\": \"all\", \"on\": false }}"
            );
            wrong = Some(unreadable(&problem));
        }
        if !is_on.unwrap_or_default() {
            choices.off.insert(id.clone());
        }
    }
    Ok((choices, wrong))
}

fn backups_in(settings: &Json) -> Result<Option<PathBuf>, Error> {
    let Some(path) = settings.get("backups") else {
        return Ok(None);
    };
    // Any other folder, written by hand, could have the backups of another document, which would be
    // deleted as the oldest of this one.
    let is_own = |path: &&Path| {
        let name = path.file_name().and_then(|name| name.to_str());
        path.is_absolute() && name.is_some_and(|name| name.starts_with("nesso-"))
    };
    let path = path.as_str().map(Path::new).filter(is_own);
    let wrong = "backups must be the full path of a folder named \"nesso-\" and an id; take it \
                 away, and choose the folder in the settings";
    Ok(Some(path.ok_or_else(|| unreadable(wrong))?.into()))
}

pub fn choices(folder: &Path) -> Result<Choices, Error> {
    Choices::of(&read(folder)?)
}

/// What they say about plugins alone, whatever is wrong with the other choices. A plugin with
/// something wrong is off.
pub fn plugins(folder: &Path) -> Result<Choices, Error> {
    Ok(plugins_in(&read(folder)?)?.0)
}

/// [`Choices::backups`] alone, in the same way.
pub fn backups(folder: &Path) -> Result<Option<PathBuf>, Error> {
    backups_in(&read(folder)?)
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

pub fn set(settings: &mut Json, name: &str, value: Json) {
    match value {
        Json::Null => drop(settings.as_object_mut().map(|all| all.remove(name))),
        Json::Object(changes) => {
            let inside = &mut settings[name];
            if !inside.is_object() {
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

/// Only the window tells the reason, which says how a permission is written: an agent could give
/// itself one.
pub fn unreadable(reason: &str) -> Error {
    Error::because(ErrorCode::InvalidSettings, reason, |_| {
        "Nesso's settings can't be read; ask the person to look at them in Nesso, which says what \
         is wrong"
            .into()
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
    use nesso_core::Types;
    use std::thread;

    #[test]
    fn a_choice_keeps_everything_else() {
        let folder = Folder::new();
        assert_eq!(choices(&folder.0), Ok(Choices::default()));
        let text = r#"{ "agents": { "claude": "read" }, "theme": "mist", "later": [1] }"#;
        fs::write(folder.0.join(FILE), text).unwrap();
        choose(&folder.0, "dark", json!(true)).unwrap();
        choose(&folder.0, "language", json!("it")).unwrap();
        choose(&folder.0, "updates", json!(false)).unwrap();
        choose(&folder.0, "theme", Json::Null).unwrap();
        for (plugin, on) in [
            ("maps", Json::Null),
            ("maps", json!(false)),
            ("review", json!(false)),
            ("maps", Json::Null),
        ] {
            choose(&folder.0, "plugins", json!({ plugin: on })).unwrap();
        }
        allow(&folder.0, "codex", Some(Access::Edit)).unwrap();
        let expected = json!({
            "agents": { "claude": "read", "codex": "edit" },
            "dark": true,
            "language": "it",
            "later": [1],
            "plugins": { "review": false },
            "updates": false,
        });
        assert_eq!(read(&folder.0), Ok(expected));
        let expected = Choices {
            theme: None,
            dark: Some(true),
            language: Some("it".into()),
            updates: Some(false),
            off: ["review".to_owned()].into(),
            ..Choices::default()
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
            r#"{ "updates": "no" }"#,
            r#"{ "plugins": ["maps"] }"#,
            r#"{ "plugins": { "maps": "off" } }"#,
            r#"{ "plugins": { "plan": { "folder": "/plan" } } }"#,
            r#"{ "backups": 7 }"#,
            r#"{ "backups": "copies" }"#,
            r#"{ "backups": "nesso-copies" }"#,
            r#"{ "backups": "/Volumes/Archive" }"#,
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
    fn a_plugin_in_a_folder_keeps_what_the_person_agreed_to() {
        let folder = Folder::new();
        let plan = Agreed {
            folder: "/plan".into(),
            read: Types::All,
            write: Types::These(["concept".into()].into()),
        };
        let choose = |value: Json| choose(&folder.0, "plugins", json!({ "plan": value })).unwrap();
        // It was off with no folder, which says nothing about this.
        choose(json!(false));
        let chosen = choose(plan.json());
        assert_eq!(chosen.folders, [("plan".to_owned(), plan.clone())].into());
        assert!(chosen.off.is_empty());
        let chosen = choose(json!({ "on": false }));
        assert_eq!(chosen.folders["plan"], plan);
        assert!(chosen.off.contains("plan"));
        let expected = json!({ "plugins": { "plan": {
            "folder": "/plan", "read": "all", "write": ["concept"], "on": false
        } } });
        assert_eq!(read(&folder.0), Ok(expected));
        // Agreeing to less takes the place of all that was there, and it stays off.
        let less = Agreed {
            read: Types::These(["concept".into()].into()),
            ..plan
        };
        let chosen = choose(less.json());
        assert_eq!(chosen.folders["plan"], less);
        assert!(chosen.off.contains("plan"));
        assert!(choose(json!({ "on": null })).off.is_empty());
        assert_eq!(choose(Json::Null), Choices::default());
    }

    #[test]
    fn a_mistake_about_a_plugin_turns_none_on_and_gives_no_more() {
        let folder = Folder::new();
        let good = json!({ "folder": "/plan", "read": ["concept"], "write": [] });
        let with = |name: &str, value: Json| {
            let mut wrong = good.clone();
            wrong[name] = value;
            wrong
        };
        for wrong in [
            json!("on"),
            json!({}),
            json!({ "folder": "/plan", "read": ["concept"] }),
            with("folder", json!("plan")),
            with("folder", json!(7)),
            with("read", json!("everything")),
            with("write", json!(["concept", 7])),
            with("on", json!("no")),
            with("of", json!(false)),
        ] {
            let all = json!({ "theme": 7, "plugins": {
                "maps": false, "plan": wrong, "review": true, "tally": good
            } });
            fs::write(folder.0.join(FILE), all.to_string()).unwrap();
            let chosen = plugins(&folder.0).unwrap();
            assert_eq!(chosen.off, ["maps".into(), "plan".into()].into(), "{wrong}");
            assert_eq!(chosen.folders["tally"].json(), good);
            assert_eq!(
                choices(&folder.0).unwrap_err().code,
                ErrorCode::InvalidSettings
            );
            // An agent reads it.
            let error = plugins_in(&all).unwrap().1.unwrap();
            assert!(!error.message.contains("folder"), "{error}");
        }
    }

    #[test]
    fn choices_made_together_are_all_kept() {
        let folder = Folder::new();
        let names: Vec<_> = (0..20).map(|n| format!("agent-{n}")).collect();
        thread::scope(|scope| {
            for name in &names {
                scope.spawn(|| allow(&folder.0, name, Some(Access::Read)).unwrap());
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
