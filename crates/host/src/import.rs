//! Reads a backup of the previous Nesso, the one before Rune, to add it to a document.

use crate::{
    Caller, Error, ErrorCode,
    commands::{add_concept, new_id, relation_type},
    order::place,
    storage::Storage,
};
use nesso_core::{Batch, Fields, Id, Operation, Value};
use rusqlite::Connection;
use serde_json::Value as Json;
use std::{
    collections::{BTreeMap, btree_map::Entry},
    fs, io,
    path::{Path, PathBuf},
};

/// The only versions read: of the backup, of the document in it, and of the document's graph.
const BACKUP: i64 = 2;
const DOCUMENT: i64 = 13;
const GRAPH: i64 = 4;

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

/// What a backup would add, already checked. The new ids are in it, so each reading can be
/// imported once.
#[derive(Debug)]
pub struct Import {
    /// When the backup was made, in milliseconds since 1970 UTC.
    pub date: i64,
    pub groups: usize,
    pub projects: usize,
    pub concepts: usize,
    pub relations: usize,
    /// Left out because they connect a concept to itself.
    pub self_relations: usize,
    /// Left out because their types have the same name, so another one says the same.
    pub identical_relations: usize,
    /// Everything but relations and their types, which depend on the types already there.
    operations: Vec<Operation>,
    types: Types,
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
    let date = text(&backup, "createdAt")?;
    let sql = "SELECT CAST(round(1000 * unixepoch(?1, 'subsec')) AS INTEGER)";
    let date: Option<i64> =
        Connection::open_in_memory()?.query_row(sql, [date], |row| row.get(0))?;
    let mut import = Import {
        date: date.ok_or_else(|| invalid("its date isn't valid"))?,
        groups: 0,
        projects: 0,
        concepts: 0,
        relations: 0,
        self_relations: 0,
        identical_relations: 0,
        operations: Vec::new(),
        types: Types::new(),
    };
    let (graph, workspace) = (&document["graph"], &document["workspace"]);
    // Saved before the first concept.
    if document.get("graph") == Some(&Json::Null) && workspace.is_null() {
        return Ok(import);
    }
    check_version(&graph["schemaVersion"], GRAPH)?;
    let language = &backup["records"]["preferences"]["preferences"]["locale"];
    let concepts = import.read_graph(list(graph, "@graph")?, language.as_str())?;
    import.read_maps(workspace, &concepts)?;
    Ok(import)
}

/// The new id of each old one.
type Ids<'a> = BTreeMap<&'a str, Id>;

impl Import {
    /// Returns the concepts.
    fn read_graph<'a>(
        &mut self,
        entries: &'a [Json],
        language: Option<&str>,
    ) -> Result<Ids<'a>, Error> {
        let mut concepts = Ids::new();
        let mut types = BTreeMap::new();
        for entry in entries {
            let (id, name) = (text(entry, "@id")?, text(entry, "rdfs:label")?);
            match entry.get("@type").map(Json::as_str) {
                None => {
                    let fields = named(name, optional_text(entry, "rdfs:comment")?);
                    self.operations
                        .push(create("concept", add(&mut concepts, id)?, fields));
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
        Ok(concepts)
    }

    /// Positions, colors, and curves stay out: they belong to the Maps plugin.
    fn read_maps(&mut self, workspace: &Json, concepts: &Ids) -> Result<(), Error> {
        let mut groups = Ids::new();
        for group in list(workspace, "mapGroups")? {
            let id = add(&mut groups, text(group, "id")?)?;
            self.operations
                .push(create("group", id, named(text(group, "name")?, None)));
        }
        self.groups = groups.len();

        let pinned = list(workspace, "pinnedMapIds")?;
        let mut projects = Ids::new();
        for map in list(workspace, "maps")? {
            let old = text(map, "id")?;
            let project = add(&mut projects, old)?;
            let mut fields = named(text(map, "name")?, optional_text(map, "notes")?);
            if let Some(group) = optional_text(map, "groupId")? {
                fields.insert("group".into(), Value::Ref(find(&groups, group)?));
            }
            if pinned.iter().any(|id| id == old) {
                fields.insert("pinned".into(), Value::Bool(true));
            }
            self.operations
                .push(create("project", project.clone(), fields));
            for member in list(map, "members")? {
                let concept = find(concepts, text(member, "id")?)?;
                self.operations.push(add_concept(project.clone(), concept));
            }
        }
        self.projects = projects.len();
        Ok(())
    }
}

impl Storage {
    /// Adds everything as one undo step, or nothing. What is already there doesn't change;
    /// relation types with the same name are reused. Groups and projects go last, in the order they
    /// have in the backup.
    pub fn import(&mut self, import: Import, caller: &Caller) -> Result<(), Error> {
        let mut operations = Vec::new();
        let mut last = BTreeMap::new();
        for mut operation in import.operations {
            if let Operation::Create {
                type_name, fields, ..
            } = &mut operation
                && ["group", "project"].contains(&&**type_name)
            {
                let group = match fields.get("group") {
                    Some(Value::Ref(id)) => Some(id.clone()),
                    _ => None,
                };
                let is_new = group.is_some();
                let list = (type_name.clone(), group);
                let order = last.entry(list).or_insert_with(|| {
                    if is_new {
                        return Some(Value::Number(1.0));
                    }
                    place(self.document(), type_name, "", None, None, &mut operations).flatten()
                });
                if let Some(Value::Number(order)) = order {
                    fields.insert("order".into(), Value::Number(*order));
                    *order += 1.0;
                }
            }
            operations.push(operation);
        }
        for (name, relations) in import.types.into_values() {
            let permissions = &caller.permissions;
            let type_id = relation_type(&name, self.document(), permissions, &mut operations)?;
            for ((source, target), id) in relations {
                let mut fields = Fields::from([
                    ("source".into(), Value::Ref(source)),
                    ("target".into(), Value::Ref(target)),
                ]);
                fields.extend(type_id.clone().map(|id| ("type".into(), Value::Ref(id))));
                operations.push(create("relation", id, fields));
            }
        }
        let batch = Batch {
            author: caller.author.clone(),
            command: "import".into(),
            operations,
        };
        Ok(self.apply(batch, &caller.permissions)?)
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

fn create(type_name: &str, id: Id, fields: Fields) -> Operation {
    Operation::Create {
        type_name: type_name.into(),
        id: Some(id),
        fields,
    }
}

fn named(name: &str, note: Option<&str>) -> Fields {
    let mut fields = Fields::from([("name".into(), Value::Text(name.into()))]);
    fields.extend(note.map(|note| ("note".into(), Value::Text(note.into()))));
    fields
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

fn check_version(version: &Json, known: i64) -> Result<(), Error> {
    let version = version.as_i64();
    let version = version.ok_or_else(|| invalid("a version is missing"))?;
    if version > known {
        let message = "This backup comes from a newer version than this Nesso can read; update \
                       this Nesso";
        return Err(Error::new(ErrorCode::NewerFormat, message));
    }
    if version < known {
        let message = "This backup has an old format; update the previous Nesso, restore the \
                       backup there if its content is no longer in it, and make a new one";
        return Err(Error::new(ErrorCode::OlderFormat, message));
    }
    Ok(())
}

fn invalid(reason: impl std::fmt::Display) -> Error {
    let message = format!(
        "This backup can't be read ({reason}); choose another, or make a new one in the previous \
         Nesso"
    );
    Error::new(ErrorCode::Damaged, message)
}

fn unknown_folder() -> Error {
    let message = "The settings of the previous Nesso don't say where its backups are; choose a \
                   backup file";
    Error::new(ErrorCode::Damaged, message)
}

#[cfg(test)]
mod tests;
