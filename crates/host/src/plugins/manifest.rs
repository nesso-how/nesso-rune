//! The manifest: the `nesso` field of a plugin's `package.json`.

use super::{
    folder::{JOINERS, is_line},
    theme::Theme,
};
use crate::{
    Command, Error, ErrorCode, Section, Sources, View,
    commands::{Action, Dialogs, Returns, commands},
    storage::json::read_field,
};
use nesso_core::{Field, FieldKind, Name, Permissions, RecordType, Types, nesso_types};
use serde_json::{Map, Value as Json};
use std::collections::{BTreeMap, BTreeSet};

/// The version of the manifest and of what a plugin finds in `require("nesso")`.
const API: &str = "0.1";

/// The icons that a plugin can choose from, by name. The app draws them.
pub const ICONS: [&str; 23] = [
    "arrow-right",
    "book-open",
    "clipboard-paste",
    "copy",
    "download",
    "file-down",
    "file-up",
    "folder",
    "glasses",
    "globe",
    "layers",
    "map",
    "pencil",
    "play",
    "plus",
    "refresh",
    "repeat",
    "scissors",
    "search",
    "share",
    "sparkles",
    "upload",
    "zap",
];

pub struct Manifest {
    pub id: Name,
    pub label: String,
    pub description: Option<String>,
    /// One of [`ICONS`].
    pub icon: Option<&'static str>,
    /// By full name, like everything below.
    pub types: BTreeMap<Name, RecordType>,
    /// Those of them about the person who studies, and not about the content.
    pub personal: BTreeSet<Name>,
    pub permissions: Permissions,
    pub commands: Vec<Command>,
    pub views: Vec<View>,
    pub sections: Vec<Section>,
    pub theme: Option<Theme>,
}

impl Manifest {
    /// That of the plugin with these files.
    pub fn of(files: &Sources, language: &str) -> Result<Self, Error> {
        let refuse = |problem: String| Error::new(ErrorCode::InvalidPlugin, problem);
        let package = files.get("package.json");
        let package = package.ok_or_else(|| refuse("The plugin has no package.json".into()))?;
        Self::read(package, language)
            .map_err(|problem| refuse(format!("The plugin's package.json: {problem}")))
    }

    /// The labels are read in this language.
    fn read(package: &str, language: &str) -> Result<Self, String> {
        let package: Json = serde_json::from_str(package).map_err(|error| error.to_string())?;
        let nesso = object("nesso", package.get("nesso"))?;
        // First, because another version can have other properties.
        if nesso.get("api") != Some(&API.into()) {
            return Err(format!(
                "nesso.api must be {API:?}, the only version this Nesso knows; update the plugin \
                 or Nesso"
            ));
        }
        let known = [
            "api",
            "commands",
            "description",
            "icon",
            "id",
            "label",
            "read",
            "sections",
            "theme",
            "types",
            "views",
            "write",
        ];
        only("nesso", &nesso, &known)?;

        let id = nesso.get("id").and_then(Json::as_str).unwrap_or_default();
        check_name("nesso.id", id)?;
        // The first are commands of the terminal, with those that `PLAN.md` adds.
        let own = ["help", "mcp", "plugin", "run", "window"].contains(&id)
            || nesso_types().contains_key(id);
        if own || commands().iter().any(|command| owner(&command.id) == id) {
            return Err(format!("nesso.id can't be {id:?}, which is Nesso's"));
        }
        let name = label("nesso", &nesso, language)?;
        if !is_line(&name, 60, JOINERS) {
            return Err(
                "nesso.label must be one line of at most 60 characters that can be seen".into(),
            );
        }
        let description = nesso.get("description");
        let description = description.map(|_| text("nesso", "description", &nesso, language));
        let icon = nesso.get("icon").map(|given| {
            let found = ICONS.into_iter().find(|name| given == name);
            found.ok_or_else(|| format!("nesso.icon must be one of {}", ICONS.join(", ")))
        });
        let is_theme = nesso.contains_key("theme");
        let theme = is_theme.then(|| Theme::read(id, name.clone(), &nesso));
        let full = |name: &str| format!("{id}.{name}");

        let declared = object("nesso.types", nesso.get("types"))?;
        let own: BTreeSet<Name> = declared.keys().map(|name| full(name).into()).collect();
        let known: BTreeSet<_> = nesso_types().into_keys().chain(own.clone()).collect();
        let (mut types, mut personal) = (BTreeMap::new(), BTreeSet::new());
        for (name, json) in &declared {
            let at = format!("nesso.types.{name}");
            let json = object(&at, Some(json))?;
            only(&at, &json, &["fields", "key", "personal", "version"])?;
            if flag(&at, &json, "personal")? {
                personal.insert(full(name).into());
            }
            let version = json.get("version").and_then(Json::as_u64);
            let version = version.and_then(|version| version.try_into().ok());
            let declared = RecordType {
                version: version.ok_or_else(|| format!("{at}.version must be a number, like 1"))?,
                fields: fields(&format!("{at}.fields"), json.get("fields"), &known)?,
                key: names(&format!("{at}.key"), json.get("key"))?,
            };
            types.insert(full(name).into(), declared);
        }

        let types_in = |list: &str, own| {
            if nesso.get(list) == Some(&"all".into()) {
                return Ok(Types::All);
            }
            let at = format!("nesso.{list}");
            let names =
                names(&at, nesso.get(list)).map_err(|problem| format!("{problem}, or \"all\""))?;
            names
                .iter()
                .try_for_each(|name| exists(&at, name, &known))?;
            Ok::<_, String>(Types::These(names.into_iter().chain(own).collect()))
        };
        let (read, write) = (types_in("read", BTreeSet::new())?, types_in("write", own)?);

        let commands = each(
            "commands",
            &nesso,
            &["label", "params", "returns"],
            |at, name, json| {
                let params = json.get("params");
                if params.is_some_and(|params| params.get("as").is_some()) {
                    // In a terminal it says who runs the command.
                    return Err(format!("{at}.params can't have \"as\", which is Nesso's"));
                }
                let mut params = object(&format!("{at}.params"), params)?;
                let mut dialogs = dialogs(at, &mut params, language)?;
                dialogs.returns = match json.get("returns").map(Json::as_str) {
                    None => None,
                    Some(Some("file")) => Some(Returns::File),
                    Some(Some("picture")) => Some(Returns::Picture),
                    _ => return Err(format!("{at}.returns can be \"file\" or \"picture\"")),
                };
                Ok(Command {
                    id: full(name),
                    label: label(at, json, language)?,
                    params: fields(&format!("{at}.params"), Some(&params.into()), &known)?,
                    dialogs,
                    action: Action::Plugin,
                })
            },
        )?;
        let views = each("views", &nesso, &["label"], |at, name, json| {
            let id = full(&format!("views.{name}"));
            let label = label(at, json, language)?;
            Ok(View { id, label })
        })?;
        let properties = ["for", "label", "several", "view"];
        let sections = each("sections", &nesso, &properties, |at, name, json| {
            let record_type = json.get("for").and_then(Json::as_str).unwrap_or_default();
            exists(&format!("{at}.for"), record_type, &known)?;
            let view = json.get("view").map(|view| {
                let id = full(&format!("views.{}", view.as_str().unwrap_or_default()));
                let found = views.iter().find(|view| view.id == id);
                let found = found.ok_or_else(|| {
                    format!("{at}.view must be the name of a view in nesso.views, not {view}")
                });
                found.map(|view| view.id.clone())
            });
            Ok(Section {
                id: full(&format!("sections.{name}")),
                label: label(at, json, language)?,
                record_type: record_type.into(),
                view: view.transpose()?,
                several: flag(at, json, "several")?,
            })
        })?;
        Ok(Self {
            id: id.into(),
            label: name,
            description: description.transpose()?,
            // Before the icon, which a theme can't have.
            theme: theme.transpose()?,
            icon: icon.transpose()?,
            types,
            personal,
            permissions: Permissions::Only { read, write },
            commands,
            views,
            sections,
        })
    }
}

/// The part of a full name that says whose it is.
pub fn owner(name: &str) -> &str {
    name.split('.').next().unwrap_or_default()
}

/// Reads what is declared in this list, given where each is, its name, and its properties.
fn each<T>(
    list: &str,
    nesso: &Map<String, Json>,
    properties: &[&str],
    read: impl Fn(&str, &str, &Map<String, Json>) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let read = |(name, json): (&String, &Json)| {
        let at = format!("nesso.{list}.{name}");
        check_name(&at, name)?;
        let json = object(&at, Some(json))?;
        only(&at, &json, properties)?;
        read(&at, name, &json)
    };
    let declared = object(&format!("nesso.{list}"), nesso.get(list))?;
    declared.iter().map(read).collect()
}

/// Empty if it isn't there.
pub fn object(at: &str, json: Option<&Json>) -> Result<Map<String, Json>, String> {
    match json {
        None => Ok(Map::new()),
        Some(Json::Object(object)) => Ok(object.clone()),
        Some(_) => Err(format!("{at} must be an object")),
    }
}

pub fn only(at: &str, object: &Map<String, Json>, known: &[&str]) -> Result<(), String> {
    match object.keys().find(|name| !known.contains(&name.as_str())) {
        Some(name) => Err(format!(
            "remove {at}.{name}; {at} can have {}",
            known.join(", ")
        )),
        None => Ok(()),
    }
}

/// False if it isn't there.
fn flag(at: &str, json: &Map<String, Json>, name: &str) -> Result<bool, String> {
    let flag = json.get(name).map_or(Some(false), Json::as_bool);
    flag.ok_or_else(|| format!("{at}.{name} must be true or false"))
}

/// Takes from the parameters of a command what a field can't have: their labels, and which one is a
/// file, which becomes a text.
fn dialogs(at: &str, params: &mut Map<String, Json>, language: &str) -> Result<Dialogs, String> {
    let mut dialogs = Dialogs::default();
    for (name, json) in params {
        let at = format!("{at}.params.{name}");
        let Json::Object(param) = json else { continue };
        if param.contains_key("label") {
            let label = label(&at, param, language)?;
            if param.get("type") != Some(&"boolean".into()) {
                return Err(format!("{at}: for now only a boolean can have a label"));
            }
            dialogs.labels.insert(name.as_str().into(), label);
            param.remove("label");
        }
        if param.get("type") == Some(&"file".into()) {
            let at = format!("{at}.extensions");
            let extensions = names(&at, param.remove("extensions").as_ref())?;
            let valid = |it: &Name| !it.is_empty() && it.bytes().all(|c| c.is_ascii_alphanumeric());
            if extensions.is_empty() || !extensions.iter().all(valid) {
                return Err(format!(r#"{at} must be a list like ["json"]"#));
            }
            let file = (name.as_str().into(), extensions);
            if dialogs.opens.replace(file).is_some() {
                return Err(format!("{at}: a command can take only one file"));
            }
            param.insert("type".into(), "text".into());
        }
    }
    Ok(dialogs)
}

fn label(at: &str, json: &Map<String, Json>, language: &str) -> Result<String, String> {
    text(at, "label", json, language)
}

/// Plain, or by language.
fn text(at: &str, name: &str, json: &Map<String, Json>, language: &str) -> Result<String, String> {
    let text = match json.get(name) {
        Some(Json::Object(texts))
            if texts.contains_key("en") && texts.values().all(Json::is_string) =>
        {
            texts.get(language).or(texts.get("en"))
        }
        text => text,
    };
    let text = text.and_then(Json::as_str).ok_or_else(|| {
        format!(
            r#"{at}.{name} must be the text people read, or one by language with English, like {{ "en": "Map" }}"#
        )
    })?;
    Ok(text.into())
}

pub fn is_plain(name: &str) -> bool {
    let valid = |c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-');
    !name.is_empty() && name.bytes().all(valid)
}

fn check_name(at: &str, name: &str) -> Result<(), String> {
    if !is_plain(name) {
        return Err(format!(
            "{at} must be a name in lowercase letters, digits, and hyphens"
        ));
    }
    Ok(())
}

fn exists(at: &str, name: &str, known: &BTreeSet<Name>) -> Result<(), String> {
    if known.contains(name) {
        return Ok(());
    }
    let known: Vec<_> = known.iter().map(|name| &**name).collect();
    let known = known.join(", ");
    Err(format!(
        "{at}: there is no record type {name:?}; use one of {known}"
    ))
}

fn names(at: &str, json: Option<&Json>) -> Result<Vec<Name>, String> {
    let list = json.map_or(Some(&[][..]), |json| json.as_array().map(Vec::as_slice));
    let names = list.and_then(|list| {
        list.iter()
            .map(|name| Some(name.as_str()?.into()))
            .collect()
    });
    names.ok_or_else(|| format!("{at} must be a list of names"))
}

fn fields(
    at: &str,
    json: Option<&Json>,
    known: &BTreeSet<Name>,
) -> Result<BTreeMap<Name, Field>, String> {
    let read = |(name, json): (String, Json)| {
        let at = format!("{at}.{name}");
        let field = read_field(&json).ok_or_else(|| {
            format!(
                r#"{at} must be "text", "number", "boolean", "date", or {{ "ref": "concept" }}; an optional one is {{ "type": "text", "optional": true }}"#
            )
        })?;
        if let FieldKind::Ref(target) = &field.kind {
            exists(&at, target, known)?;
        }
        Ok((name.into(), field))
    };
    object(at, json)?.into_iter().map(read).collect()
}
