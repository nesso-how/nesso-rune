//! Reads a backup of the previous Nesso, the one before Rune, to add it to a document.

use crate::{
    Caller, Error, ErrorCode,
    commands::{create, membership, new_id, relation_type},
    storage::Storage,
};
use nesso_core::{Id, Operation, Value};
use rusqlite::Connection;
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    fs, io,
    path::{Path, PathBuf},
};

/// The only versions read: of the backup, of the document in it, of the document's graph, and of
/// what plugins saved.
const BACKUP: i64 = 2;
const DOCUMENT: i64 = 13;
const GRAPH: i64 = 4;
const PLUGIN_STORAGE: i64 = 4;

/// The names of the colors that follow the theme; any other is `#rrggbb`.
const PRESETS: [&str; 8] = [
    "neutral", "sand", "peach", "rose", "sage", "mint", "sky", "lavender",
];

/// The relation types that came with the previous Nesso: id, saved name, and the names shown in
/// English, Italian, and Chinese. The first was the hidden default, which becomes no type.
#[rustfmt::skip]
const VOCABULARY: [(&str, &str, [&str; 3]); 10] = [
    ("urn:uuid:c7aeeb73-f438-5bc6-a02b-87c06755a15d", "linksTo", ["", "", ""]),
    ("urn:uuid:6e17da14-65d3-5752-a73b-c9be499e7dc1", "partOf", ["is part of", "è parte di", "属于"]),
    ("urn:uuid:d0804bfa-37bc-507b-a469-8e0c4d694314", "causes", ["causes", "causa", "导致"]),
    ("urn:uuid:5fc5360c-cc6d-5f1b-919b-460f1aebb2c1", "kindOf", ["is a kind of", "è un tipo di", "是一种"]),
    ("urn:uuid:c397889b-cd8c-5ecb-ace8-2c64eb08b68e", "dependsOn", ["depends on", "dipende da", "依赖于"]),
    ("urn:uuid:5dc6fba9-f6d9-5c8a-b8b0-4c2cab405d7a", "exampleOf", ["is an example of", "è un esempio di", "是…的例子"]),
    ("urn:uuid:3370d2fa-93d4-546f-a673-40fecc6ece5c", "contradicts", ["contradicts", "contraddice", "与…矛盾"]),
    ("urn:uuid:5c410d1e-66bf-5b83-ae3f-ee6b1516dd16", "defines", ["defines", "definisce", "定义"]),
    ("urn:uuid:d0b446ba-f3c9-514b-a046-9611c1af18b5", "enables", ["enables", "rende possibile", "促成"]),
    ("urn:uuid:2f232a4b-1ea4-55fc-a2df-eafad150c655", "precedes", ["precedes", "precede", "先于"]),
];

/// What a backup would add, already checked.
#[derive(Debug)]
pub struct Import {
    /// When the backup was made, in milliseconds since 1970 UTC.
    pub date: i64,
    pub groups: usize,
    pub projects: usize,
    pub concepts: usize,
    pub relations: usize,
    /// How concepts were recalled in reviews.
    pub ratings: usize,
    /// Left out because they connect a concept to itself.
    pub self_relations: usize,
    /// Left out because their types have the same name, so another one says the same.
    pub identical_relations: usize,
    /// What creates everything but the relations and their types.
    commands: Vec<(&'static str, Json)>,
    types: Types,
    /// The records of the Maps plugin, where the concepts are and how they look, and how the
    /// relations are bent; and those of the Review plugin, the ratings.
    of_plugins: Vec<Operation>,
}

/// The name of each relation type and the ids of its relations, by source and target. The key is
/// the name in lowercase; it is empty for no type.
type Types = BTreeMap<String, (String, BTreeMap<(Id, Id), Id>)>;

/// The latest automatic backup, given the folder where the previous Nesso keeps its settings.
/// `None` if there isn't any.
pub fn latest(folder: &Path) -> Result<Option<PathBuf>, Error> {
    let settings = |name: &str| match fs::read(folder.join(name)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Json::Null),
        text => serde_json::from_slice(&text?).map_err(|_| unknown_folder()),
    };
    let chosen = match &settings("automatic-backups.json")?["directory"] {
        Json::Null => None,
        Json::String(directory) => Some(PathBuf::from(directory)),
        _ => return Err(unknown_folder()),
    };
    let backups = match &chosen {
        None => folder.join("backups"),
        Some(directory) => {
            let id = match &settings("data-location.json")?["identity"] {
                Json::String(id) => id.clone(),
                _ => fs::read_to_string(folder.join(".nesso-data-id"))
                    .map_err(|_| unknown_folder())?,
            };
            directory.join(format!("nesso-{id}"))
        }
    };
    let entries = match fs::read_dir(&backups) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if chosen.is_none() {
                return Ok(None);
            }
            let message = format!(
                "The backup folder {} can't be found; connect its disk, or choose a backup file",
                backups.display()
            );
            return Err(Error::new(ErrorCode::Disk, message));
        }
        entries => entries?,
    };
    let mut latest = None;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().into_string().unwrap_or_default();
        // The date comes first in the rest of the name.
        let is_backup = name.starts_with("nesso-auto-") && name.ends_with(".json");
        if is_backup && entry.file_type()?.is_file() {
            latest = latest.max(Some(name));
        }
    }
    Ok(latest.map(|name| backups.join(name)))
}

/// Reads and checks a whole backup, without changing anything.
pub fn read(file: &Path) -> Result<Import, Error> {
    let backup: Json = serde_json::from_slice(&fs::read(file)?).map_err(invalid)?;
    if backup["format"] != "nesso-backup" {
        return Err(invalid("it isn't a Nesso backup"));
    }
    check_version(&backup["version"], BACKUP)?;
    let document = &backup["records"]["document"];
    check_version(&document["version"], DOCUMENT)?;
    let dates = Connection::open_in_memory()?;
    let mut import = Import {
        date: date(&dates, text(&backup, "createdAt")?)?,
        groups: 0,
        projects: 0,
        concepts: 0,
        relations: 0,
        ratings: 0,
        self_relations: 0,
        identical_relations: 0,
        commands: Vec::new(),
        types: Types::new(),
        of_plugins: Vec::new(),
    };
    let (graph, workspace) = (&document["graph"], &document["workspace"]);
    // Saved before the first concept.
    if document.get("graph") == Some(&Json::Null) && workspace.is_null() {
        return Ok(import);
    }
    check_version(&graph["schemaVersion"], GRAPH)?;
    let language = &backup["records"]["preferences"]["preferences"]["locale"];
    let (concepts, types) = import.read_graph(list(graph, "@graph")?, language.as_str())?;
    import.read_maps(workspace, &concepts, &types)?;
    import.read_ratings(&backup["records"]["plugin-storage"], &concepts, &dates)?;
    Ok(import)
}

/// The new id of each old one.
type Ids<'a> = BTreeMap<&'a str, Id>;
/// The key in [`Types`] of each old relation type.
type Keys<'a> = BTreeMap<&'a str, String>;

impl Import {
    /// Returns the concepts and the relation types.
    fn read_graph<'a>(
        &mut self,
        entries: &'a [Json],
        language: Option<&str>,
    ) -> Result<(Ids<'a>, Keys<'a>), Error> {
        let mut concepts = Ids::new();
        let mut types = Keys::new();
        for entry in entries {
            let (id, name) = (text(entry, "@id")?, text(entry, "rdfs:label")?);
            match entry.get("@type").map(Json::as_str) {
                None => {
                    let id = add(&mut concepts, id)?;
                    let note = optional_text(entry, "rdfs:comment")?;
                    let params = json!({ "id": *id, "name": name, "note": note });
                    self.commands.push(("concept.create", params));
                }
                Some(Some("rdf:Property")) => {
                    let name = shown_name(id, name, language).trim();
                    let key = name.to_lowercase();
                    let new = || (name.into(), BTreeMap::new());
                    self.types.entry(key.clone()).or_insert_with(new);
                    if types.insert(id, key).is_some() {
                        return Err(invalid(format!("{id} is there twice")));
                    }
                }
                Some(_) => return Err(invalid(format!("{id} has an unknown type"))),
            }
        }
        self.concepts = concepts.len();

        for entry in entries.iter().filter(|entry| entry.get("@type").is_none()) {
            let source = find(&concepts, text(entry, "@id")?)?;
            // Every other property is a relation type with its targets.
            for property in entry.as_object().into_iter().flat_map(|entry| entry.keys()) {
                if ["@id", "rdfs:label", "rdfs:comment"].contains(&property.as_str()) {
                    continue;
                }
                let key = types.get(property.as_str());
                let key = key.ok_or_else(|| invalid(format!("{property} is missing")))?;
                let (_, relations) = self.types.entry(key.clone()).or_default();
                for target in list(entry, property)? {
                    let target = find(&concepts, text(target, "@id")?)?;
                    if source == target {
                        self.self_relations += 1;
                        continue;
                    }
                    match relations.entry((source.clone(), target)) {
                        Entry::Occupied(_) => self.identical_relations += 1,
                        Entry::Vacant(relation) => {
                            relation.insert(new_id()?);
                            self.relations += 1;
                        }
                    }
                }
            }
        }
        Ok((concepts, types))
    }

    /// A place, a color, a style, or a bend that isn't valid is left out.
    fn read_maps(&mut self, workspace: &Json, concepts: &Ids, types: &Keys) -> Result<(), Error> {
        let mut groups = Ids::new();
        for group in list(workspace, "mapGroups")? {
            let id = add(&mut groups, text(group, "id")?)?;
            let params = json!({ "id": *id, "name": text(group, "name")? });
            self.commands.push(("group.create", params));
        }
        self.groups = groups.len();

        let pinned = list(workspace, "pinnedMapIds")?;
        let mut projects = Ids::new();
        for map in list(workspace, "maps")? {
            let old = text(map, "id")?;
            let project = add(&mut projects, old)?;
            let group = optional_text(map, "groupId")?;
            let group = group.map(|group| find(&groups, group)).transpose()?;
            let is_pinned = pinned.iter().any(|id| id == old);
            let params = json!({
                "id": *project,
                "name": text(map, "name")?,
                "note": optional_text(map, "notes")?,
                "group": group.as_deref(),
                "pinned": is_pinned.then_some(true),
            });
            self.commands.push(("project.create", params));
            let mut members = Ids::new();
            for member in list(map, "members")? {
                let old = text(member, "id")?;
                let concept = find(concepts, old)?;
                let params = json!({ "project": *project, "concept": *concept });
                self.commands.push(("project.add-concept", params));
                let membership = membership(&project, &concept);
                let [x, y] = ["x", "y"].map(|axis| number(&member["position"][axis]));
                if let (Some(x), Some(y)) = (x, y) {
                    let membership = Value::Ref(membership.clone());
                    let mut fields = vec![("membership", membership), ("x", x), ("y", y)];
                    fields.extend(color(&member["color"]).map(|color| ("color", color)));
                    for style in ["bold", "italic", "strikethrough"] {
                        let given = member[style].as_bool();
                        fields.extend(given.map(|given| (style, Value::Bool(given))));
                    }
                    self.of_plugins.push(on_map("maps.node", fields));
                }
                members.insert(old, membership);
            }
            // Relations that became one keep the first bend.
            let mut bent = BTreeSet::new();
            for curve in map["relationBends"].as_array().into_iter().flatten() {
                let read = || {
                    let [source, target] = ["source", "target"].map(|end| curve[end].as_str());
                    let (source, target) = (source?, target?);
                    let ends = (concepts.get(source)?.clone(), concepts.get(target)?.clone());
                    let (_, relations) = &self.types[types.get(curve["predicate"].as_str()?)?];
                    let relation = relations.get(&ends)?;
                    let fields = vec![
                        ("project", Value::Ref(project.clone())),
                        ("relation", Value::Ref(relation.clone())),
                        ("source", Value::Ref(members.get(source)?.clone())),
                        ("target", Value::Ref(members.get(target)?.clone())),
                        ("bend", number(&curve["bend"])?),
                    ];
                    Some((relation.clone(), on_map("maps.curve", fields)))
                };
                if let Some((relation, curve)) = read()
                    && bent.insert(relation)
                {
                    self.of_plugins.push(curve);
                }
            }
        }
        self.projects = projects.len();
        Ok(())
    }

    /// The backup has the last 20 of each concept.
    fn read_ratings(
        &mut self,
        storage: &Json,
        concepts: &Ids,
        dates: &Connection,
    ) -> Result<(), Error> {
        if storage.is_null() {
            return Ok(());
        }
        check_version(&storage["version"], PLUGIN_STORAGE)?;
        let plugins = list(storage, "plugins")?.iter();
        // The other one with this name would be a copy that its developer tries.
        let review = |it: &&Json| it["pluginId"] == "@nesso-how/review" && it["local"] == false;
        for plugin in plugins.filter(review) {
            for record in list(plugin, "records")? {
                let concept = record["scope"]["id"].as_str();
                let Some(concept) = concept.and_then(|id| concepts.get(id)) else {
                    continue;
                };
                for rating in list(&record["value"], "logs")? {
                    let given = rating["rating"].as_u64().filter(|it| (1..=4).contains(it));
                    let given = given.ok_or_else(|| invalid("a rating isn't from 1 to 4"))?;
                    let at = date(dates, text(rating, "reviewTime")?)?;
                    let fields = [
                        ("concept".into(), Value::Ref(concept.clone())),
                        ("at".into(), Value::Date(at)),
                        ("rating".into(), Value::Number(given as f64)),
                    ];
                    let rating = create("review.answer", new_id()?, fields.into());
                    self.of_plugins.push(rating);
                    self.ratings += 1;
                }
            }
        }
        Ok(())
    }
}

impl Storage {
    /// Adds everything as one undo step, or nothing. What is already there doesn't change;
    /// relation types with the same name are reused. Groups and projects go last, in the order they
    /// have in the backup. Names keep their length.
    pub fn import(&mut self, import: Import, caller: &Caller) -> Result<(), Error> {
        self.transaction("import", caller, |commands| {
            for (command, params) in import.commands {
                commands.try_run(command, params)?;
            }
            // In one batch, because the core checks all the relations of a concept each time.
            let mut operations = Vec::new();
            let permissions = &caller.permissions;
            for (name, relations) in import.types.into_values() {
                let kind = relation_type(&name, commands.document(), permissions, &mut operations)?;
                for ((source, target), id) in relations {
                    let ends = [("source", source), ("target", target)].into_iter();
                    let ends = ends.chain(kind.clone().map(|kind| ("type", kind)));
                    let fields = ends.map(|(name, id)| (name.into(), Value::Ref(id)));
                    operations.push(create("relation", id, fields.collect()));
                }
            }
            operations.extend(import.of_plugins);
            commands.changes.apply(operations, permissions)?;
            Ok(())
        })
    }
}

/// The name the previous Nesso showed. One that the person changed stays as it is.
fn shown_name<'a>(id: &str, name: &'a str, language: Option<&str>) -> &'a str {
    let mut vocabulary = VOCABULARY.iter();
    let Some((_, _, names)) = vocabulary.find(|known| (known.0, known.1) == (id, name)) else {
        return name;
    };
    match language {
        Some("it") => names[1],
        Some("zh-CN") => names[2],
        _ => names[0],
    }
}

fn add<'a>(ids: &mut Ids<'a>, old: &'a str) -> Result<Id, Error> {
    let id = new_id()?;
    match ids.insert(old, id.clone()) {
        None => Ok(id),
        Some(_) => Err(invalid(format!("{old} is there twice"))),
    }
}

fn find(ids: &Ids, old: &str) -> Result<Id, Error> {
    let id = ids.get(old).cloned();
    id.ok_or_else(|| invalid(format!("{old} is missing")))
}

/// In milliseconds since 1970 UTC.
fn date(sqlite: &Connection, text: &str) -> Result<i64, Error> {
    let sql = "SELECT CAST(round(1000 * unixepoch(?1, 'subsec')) AS INTEGER)";
    let date: Option<i64> = sqlite.query_row(sql, [text], |row| row.get(0))?;
    date.ok_or_else(|| invalid("a date isn't valid"))
}

fn text<'a>(json: &'a Json, name: &str) -> Result<&'a str, Error> {
    optional_text(json, name)?.ok_or_else(|| invalid(format!("{name} is missing")))
}

fn optional_text<'a>(json: &'a Json, name: &str) -> Result<Option<&'a str>, Error> {
    match json.get(name) {
        None => Ok(None),
        Some(Json::String(text)) => Ok(Some(text)),
        Some(_) => Err(invalid(format!("{name} isn't text"))),
    }
}

fn list<'a>(json: &'a Json, name: &str) -> Result<&'a [Json], Error> {
    let list = json.get(name).and_then(Json::as_array);
    Ok(list.ok_or_else(|| invalid(format!("{name} isn't a list")))?)
}

/// The scene of a map has 32-bit numbers, and one that isn't finite there stops the whole map.
fn number(json: &Json) -> Option<Value> {
    let number = json.as_f64().filter(|number| (*number as f32).is_finite());
    number.map(Value::Number)
}

fn color(json: &Json) -> Option<Value> {
    let is_color = |color: &&str| match color.strip_prefix('#') {
        Some(code) => code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_hexdigit()),
        None => PRESETS.contains(color),
    };
    let color = json.as_str().filter(is_color);
    color.map(|color| Value::Text(color.into()))
}

/// Creates a record whose id derives from its key.
fn on_map(type_name: &str, fields: Vec<(&str, Value)>) -> Operation {
    Operation::Create {
        type_name: type_name.into(),
        id: None,
        fields: fields
            .into_iter()
            .map(|(name, value)| (name.into(), value))
            .collect(),
    }
}

fn check_version(version: &Json, known: i64) -> Result<(), Error> {
    let version = version.as_i64();
    let version = version.ok_or_else(|| invalid("a version is missing"))?;
    if version > known {
        let message = "This backup comes from a newer version than this Nesso can read; update \
                       this Nesso";
        return Err(Error::new(ErrorCode::NewerFormat, message));
    }
    if version < known {
        let message = "This backup has an old format; update your current Nesso, restore the \
                       backup there if its content is no longer in it, and make a new one";
        return Err(Error::new(ErrorCode::OlderFormat, message));
    }
    Ok(())
}

fn invalid(reason: impl std::fmt::Display) -> Error {
    Error::because(ErrorCode::Damaged, reason, |reason| {
        format!(
            "This backup can't be read ({reason}); choose another, or make a new one in the \
             previous Nesso"
        )
    })
}

fn unknown_folder() -> Error {
    let message = "The settings of your current Nesso don't say where its backups are; choose a \
                   backup file";
    Error::new(ErrorCode::Damaged, message)
}

#[cfg(test)]
mod tests;
