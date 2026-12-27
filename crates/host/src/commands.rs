//! Everything a person can do to a document, for the window, the CLI, MCP, and plugins.

use crate::{Error, ErrorCode, order::place, storage::Storage};
use nesso_core::{
    Author, Document, Field, FieldKind, Fields, Id, Name, Operation, Permissions, Record, Value,
    Visit, nesso_types,
};
use rusqlite::Connection;
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone)]
pub struct Command {
    /// It never changes, because plugins and agents rely on it.
    pub id: String,
    pub label: String,
    pub params: BTreeMap<Name, Field>,
    pub dialogs: Dialogs,
    pub(crate) action: Action,
}

/// What the window asks the person when it runs a command of a plugin.
#[derive(Clone, Default)]
pub struct Dialogs {
    /// The question of each parameter that has one, all of them true or false.
    pub labels: BTreeMap<Name, String>,
    /// The parameter that is the text of a file, and the extensions it can have.
    pub opens: Option<(Name, Vec<Name>)>,
    pub returns: Option<Returns>,
}

/// What a command gives to save, instead of an answer.
#[derive(Clone, Copy, PartialEq)]
pub enum Returns {
    /// See [`file`](crate::file).
    File,
    /// Of what the center of the window shows. The answer has only its
    /// [`file_name`](crate::file_name), without what Nesso adds.
    Picture,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    /// These three act on a record type.
    Create(&'static str),
    Update,
    Delete,
    AcceptNote,
    Move(&'static str),
    AddConcept,
    RemoveConcept,
    /// These two only read.
    ListProjects,
    ShowProject,
    Undo,
    Redo,
    /// See [`Plugins::run`](crate::Plugins::run).
    Plugin,
}

/// Who runs a command, and what they may change.
#[derive(Clone)]
pub struct Caller {
    pub author: Author,
    pub permissions: Permissions,
    /// If it is writing something that is saved as it is written, all of it is one undo step.
    pub visit: Option<Visit>,
}

/// The person, who may change everything.
pub fn person() -> Caller {
    Caller {
        author: Author::Person,
        permissions: Permissions::All,
        visit: None,
    }
}

/// Parameters already checked against their declaration; `None` for `null`.
type Params = BTreeMap<Name, Option<Value>>;

pub(crate) fn commands() -> Vec<Command> {
    let param = |name: &str, kind, required| (Name::from(name), Field { kind, required });
    let reference = |target: &str| FieldKind::Ref(target.into());
    let delete_orphans = || param("delete-orphans", FieldKind::Bool, false);
    let command = |id: &str, label: &str, params: &[(Name, Field)], action| Command {
        id: id.into(),
        label: label.into(),
        params: params.iter().cloned().collect(),
        dialogs: Dialogs::default(),
        action,
    };

    let types = nesso_types();
    let mut commands = Vec::new();
    for name in ["group", "project", "concept", "relation"] {
        let mut create = types[name].fields.clone();
        // The host sets it, when creating and moving.
        create.remove("order");
        if name == "relation" {
            // Its name, not its id.
            create.extend([param("type", FieldKind::Text, false)]);
        }
        let mut update = create.clone();
        update.values_mut().for_each(|field| field.required = false);
        let mut delete = BTreeMap::new();
        create.extend([param("id", FieldKind::Text, false)]);
        update.extend([param("id", reference(name), true)]);
        delete.extend([param("id", reference(name), true)]);
        match name {
            "concept" => create.extend([param("project", reference("project"), false)]),
            "project" => {
                // `project.move` does it, because it also needs a place there.
                update.remove("group");
                delete.extend([delete_orphans()]);
            }
            _ => {}
        }
        for (verb, label, params, action) in [
            ("create", "Create", create, Action::Create(name)),
            ("update", "Update", update, Action::Update),
            ("delete", "Delete", delete, Action::Delete),
        ] {
            commands.push(Command {
                id: format!("{name}.{verb}"),
                label: format!("{label} {name}"),
                params,
                dialogs: Dialogs::default(),
                action,
            });
        }
    }
    let project = param("project", reference("project"), true);
    let concept = param("concept", reference("concept"), true);
    for name in ["concept", "project"] {
        commands.push(command(
            &format!("{name}.accept-note"),
            &format!("Accept {name} note"),
            &[param("id", reference(name), true)],
            Action::AcceptNote,
        ));
    }
    commands.extend([
        command(
            "group.move",
            "Move group",
            &[
                param("id", reference("group"), true),
                param("before", reference("group"), false),
            ],
            Action::Move("group"),
        ),
        command(
            "project.move",
            "Move project",
            &[
                param("id", reference("project"), true),
                param("before", reference("project"), false),
                param("group", reference("group"), false),
            ],
            Action::Move("project"),
        ),
        command(
            "project.add-concept",
            "Add concept to project",
            &[project.clone(), concept.clone()],
            Action::AddConcept,
        ),
        command(
            "project.remove-concept",
            "Remove concept from project",
            &[project, concept, delete_orphans()],
            Action::RemoveConcept,
        ),
        command("project.list", "List projects", &[], Action::ListProjects),
        command(
            "project.show",
            "Show project",
            &[param("id", reference("project"), true)],
            Action::ShowProject,
        ),
        command("history.undo", "Undo", &[], Action::Undo),
        command("history.redo", "Redo", &[], Action::Redo),
    ]);
    commands
}

/// The most characters that a name given to a command can have, by the type of the record. For a
/// relation it is the name of its type. A field for a name must stop there too, with the same
/// count: `char`s, as Rune's `max_len`.
pub fn name_limit(type_name: &str) -> usize {
    match type_name {
        "concept" => 60,
        "relation" => 30,
        "project" => 70,
        _ => usize::MAX,
    }
}

/// The records of a type, by id: all of them, or those whose reference `by` is to this id. The type
/// and the reference must be declared.
pub fn records(document: &Document, type_name: &str, by: Option<(&str, &str)>) -> Vec<Arc<Record>> {
    let by = by.map(|(field, id)| (field.into(), Value::Ref(id.into())));
    let found = document.list(type_name, &by.into_iter().collect());
    found.expect("the type and the reference are declared")
}

/// The concepts that are in this project only, which `delete-orphans` deletes.
pub fn orphans(document: &Document, project: &str) -> Vec<Id> {
    let memberships = |field, id| records(document, "membership", Some((field, id)));
    memberships("project", project)
        .iter()
        .filter_map(|membership| membership.reference("concept"))
        .filter(|concept| memberships("concept", concept).len() == 1)
        .cloned()
        .collect()
}

impl Storage {
    /// Runs a command in full, as one undo step, or not at all.
    pub fn run(&mut self, command: &str, params: Json, caller: &Caller) -> Result<Json, Error> {
        let found = find(command, commands())?;
        let undo = match found.action {
            Action::Undo => true,
            Action::Redo => false,
            _ => {
                return self.transaction(command, caller, |commands| commands.run(command, params));
            }
        };
        found.read(params, self.document())?;
        caller.permissions.check_all()?;
        self.travel(undo, &caller.author)
    }

    /// Runs several commands as one undo step with this name, or none of them if `change` or any
    /// command fails, even if `change` ignores that error. Each sees what the ones before it did.
    pub fn transaction<T>(
        &mut self,
        name: &str,
        caller: &Caller,
        change: impl FnOnce(&mut Transaction) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.lend(name, caller, |mut transaction| {
            let result = change(&mut transaction);
            (transaction, result)
        })
    }

    /// As [`transaction`](Self::transaction), for a script, whose functions can't borrow it.
    pub(crate) fn lend<T>(
        &mut self,
        name: &str,
        caller: &Caller,
        change: impl FnOnce(Transaction) -> (Transaction, Result<T, Error>),
    ) -> Result<T, Error> {
        let (author, visit) = (caller.author.clone(), caller.visit.clone());
        self.change(author, name.into(), visit, |changes| {
            let (transaction, result) = change(Transaction {
                changes,
                caller: caller.clone(),
                failed: None,
            });
            let failed = transaction.failed;
            let result = result.and_then(|value| failed.map_or(Ok(value), Err));
            (transaction.changes, result)
        })
    }

    /// Undoes or redoes. Only a person can do it to the changes of others.
    fn travel(&mut self, undo: bool, author: &Author) -> Result<Json, Error> {
        self.finish_arriving();
        let document = self.document();
        let step = if undo {
            document.next_undo()
        } else {
            document.next_redo()
        };
        let Some(step) = step else {
            return Ok(Json::Null);
        };
        if *author != Author::Person && *author != step.author {
            let message = format!(
                "The last change, {}, isn't yours; leave it, or ask the person to do this",
                step.command
            );
            return Err(Error::new(ErrorCode::NotYourChange, message));
        }
        let author = match &step.author {
            Author::Person => json!("person"),
            Author::Plugin(name) => json!({ "plugin": **name }),
            Author::Agent(name) => json!({ "agent": **name }),
        };
        let result = json!({ "command": *step.command, "author": author });
        if undo {
            self.undo()?;
        } else {
            self.redo()?;
        }
        Ok(result)
    }
}

/// Commands being run as one undo step: see [`Storage::transaction`].
pub struct Transaction {
    pub(crate) changes: nesso_core::Transaction,
    pub(crate) caller: Caller,
    /// The first error of a change.
    pub(crate) failed: Option<Error>,
}

impl Transaction {
    /// The document with the changes made so far.
    pub fn document(&self) -> &Document {
        self.changes.document()
    }

    /// Runs any command but undo and redo.
    pub fn run(&mut self, command: &str, params: Json) -> Result<Json, Error> {
        self.attempt(|transaction| {
            transaction.check_name(command, &params)?;
            transaction.try_run(command, params)
        })
    }

    /// Refuses a name over its limit, unless a record already has it: so one that was imported can
    /// be saved again as it is, and copied.
    fn check_name(&self, command: &str, params: &Json) -> Result<(), Error> {
        let type_name = command.split('.').next().unwrap_or_default();
        let (param, named) = match type_name {
            "relation" => ("type", "relation-type"),
            _ => ("name", type_name),
        };
        let name = params[param].as_str().unwrap_or_default();
        let (limit, length) = (name_limit(type_name), name.chars().count());
        if length <= limit {
            return Ok(());
        }
        // Otherwise the answer would tell which names exist.
        if self.caller.permissions.check_read(named).is_ok() {
            let same = [("name".into(), Value::Text(name.into()))].into();
            if !self.document().list(named, &same)?.is_empty() {
                return Ok(());
            }
        }
        let message = format!(
            "{command}: {param} can have at most {limit} characters, and this has {length}; \
             shorten it"
        );
        let [limit, length] = [limit, length].map(|count| count as u32);
        Err(Error::new(
            ErrorCode::NameTooLong { limit, length },
            message,
        ))
    }

    /// Makes a change that takes back all the others if it fails.
    pub(crate) fn attempt<T>(
        &mut self,
        change: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let result = change(self);
        if let Err(error) = &result {
            self.failed.get_or_insert_with(|| error.clone());
        }
        result
    }

    /// As [`run`](Self::run), with names of any length and without taking back the other changes
    /// if it fails.
    pub(crate) fn try_run(&mut self, command: &str, params: Json) -> Result<Json, Error> {
        let command = find(command, commands())?;
        let caller = &self.caller;
        let document = self.changes.document();
        let mut params = command.read(params, document)?;
        let mut take = |name: &str| match params.remove(name).flatten() {
            Some(Value::Ref(id) | Value::Text(id)) => Some(id),
            _ => None,
        };
        let (id, project, concept) = (take("id"), take("project"), take("concept"));
        let before = take("before");
        let delete_orphans = params.remove("delete-orphans") == Some(Some(Value::Bool(true)));
        if delete_orphans {
            // Otherwise the answer would tell which concepts are in other projects.
            caller.permissions.check_read("membership")?;
        }

        let mut operations = Vec::new();
        if let Some(Some(Value::Text(name))) = params.get("type") {
            let id = relation_type(name, document, &caller.permissions, &mut operations)?;
            params.insert("type".into(), id.map(Value::Ref));
        }
        let mut created = None;
        // `read` has checked that the required parameters are there.
        match command.action {
            Action::Undo | Action::Redo | Action::Plugin => {
                let message = format!(
                    "{} can't be part of another change; run it on its own",
                    command.id
                );
                return Err(Error::new(ErrorCode::UnknownCommand, message));
            }
            Action::ListProjects => {
                caller.permissions.check_read("project")?;
                return Ok(named(records(document, "project", None)));
            }
            Action::ShowProject => {
                for name in [
                    "project",
                    "membership",
                    "concept",
                    "relation",
                    "relation-type",
                ] {
                    caller.permissions.check_read(name)?;
                }
                return Ok(overview(document, &id.unwrap_or_default()));
            }
            Action::Create(type_name) => {
                let id = id.map_or_else(new_id, Ok)?;
                if ["group", "project"].contains(&type_name) {
                    let group = params.get("group").and_then(Option::as_ref);
                    let last = place(document, type_name, &id, group, None, &mut operations);
                    params.insert("order".into(), last.flatten());
                }
                let fields = params.into_iter().filter_map(|(k, v)| Some((k, v?)));
                operations.push(create(type_name, id.clone(), fields.collect()));
                if let Some(project) = project {
                    operations.push(add_concept(project, id.clone()));
                }
                created = Some(id);
            }
            Action::Update => operations.push(Operation::Update {
                id: id.unwrap_or_default(),
                fields: params,
            }),
            Action::AcceptNote => operations.push(Operation::Accept {
                id: id.unwrap_or_default(),
            }),
            Action::Delete => {
                let id = id.unwrap_or_default();
                if delete_orphans {
                    let orphans = orphans(document, &id).into_iter();
                    operations.extend(orphans.map(|id| Operation::Delete { id }));
                }
                operations.push(Operation::Delete { id });
            }
            Action::Move(type_name) => {
                let id = id.unwrap_or_default();
                // Otherwise a refusal would tell which projects are in a group.
                caller.permissions.check_read(type_name)?;
                if type_name == "project" && !params.contains_key("group") {
                    let now = document
                        .get(&id)
                        .and_then(|record| record.fields.get("group"));
                    params.insert("group".into(), now.cloned());
                }
                let group = params.get("group").and_then(Option::as_ref);
                let before = before.as_ref();
                let order = place(document, type_name, &id, group, before, &mut operations);
                let order = order.ok_or_else(|| {
                    let message = format!(
                        "{}: before must be another {type_name} in the same place; leave it out \
                         to go last",
                        command.id
                    );
                    Error::new(ErrorCode::InvalidParameter, message)
                })?;
                params.insert("order".into(), order);
                operations.push(Operation::Update { id, fields: params });
            }
            Action::AddConcept => {
                let (project, concept) = (project.unwrap_or_default(), concept.unwrap_or_default());
                created = Some(membership(&project, &concept));
                operations.push(add_concept(project, concept));
            }
            Action::RemoveConcept => {
                let (project, concept) = (project.unwrap_or_default(), concept.unwrap_or_default());
                let id = membership(&project, &concept);
                operations.push(Operation::Delete { id });
                if delete_orphans && orphans(document, &project).contains(&concept) {
                    operations.push(Operation::Delete { id: concept });
                }
            }
        }
        self.changes.apply(operations, &caller.permissions)?;
        Ok(created.map_or_else(|| json!({}), |id| json!({ "id": *id })))
    }
}

/// The id and the name of each record, by name.
fn named(mut records: Vec<Arc<Record>>) -> Json {
    records.sort_by_cached_key(|record| record.text("name").map(str::to_lowercase));
    let named = |it: &Arc<Record>| json!({ "id": *it.id, "name": it.text("name") });
    records.iter().map(named).collect()
}

/// The concepts of a project, and the relations between them as a person would read them.
fn overview(document: &Document, project: &str) -> Json {
    let name = |id: &Id| document.get(id).and_then(|it| it.text("name"));
    let inside = |id: &Id| document.get(&membership(project, id)).is_some();
    let concepts = records(document, "membership", Some(("project", project)));
    let concepts = concepts.iter().filter_map(|it| it.reference("concept"));
    let concepts: Vec<_> = concepts
        .filter_map(|id| document.get(id).cloned())
        .collect();
    let relations = concepts
        .iter()
        .flat_map(|source| records(document, "relation", Some(("source", &source.id))))
        .filter_map(|relation| {
            let target = relation.reference("target").filter(|id| inside(id))?;
            let kind = relation.reference("type").and_then(name).unwrap_or("→");
            let source = name(relation.reference("source")?)?;
            let text = format!("{source} {kind} {}", name(target)?);
            Some(json!({ "id": *relation.id, "text": text }))
        });
    let relations = relations.collect::<Json>();
    json!({ "name": name(&project.into()), "concepts": named(concepts), "relations": relations })
}

pub(crate) fn find(id: &str, mut commands: Vec<Command>) -> Result<Command, Error> {
    if let Some(index) = commands.iter().position(|command| command.id == id) {
        return Ok(commands.swap_remove(index));
    }
    let known: Vec<_> = commands.into_iter().map(|command| command.id).collect();
    let known = known.join(", ");
    let message = format!("There is no command {id:?}; use one of {known}");
    Err(Error::new(ErrorCode::UnknownCommand, message))
}

impl Command {
    /// Checks the parameters: known, present, of the right type, and pointing to records that
    /// exist.
    pub(crate) fn read(&self, params: Json, document: &Document) -> Result<Params, Error> {
        let command = &self.id;
        let refuse = |problem| {
            let message = format!("{command}: {problem}");
            Err(Error::new(ErrorCode::InvalidParameter, message))
        };
        let Json::Object(params) = params else {
            return refuse("pass the parameters as a JSON object".into());
        };
        let mut read = Params::new();
        for (name, json) in params {
            let Some(field) = self.params.get(name.as_str()) else {
                let known: Vec<_> = self.params.keys().map(|name| &**name).collect();
                let known = known.join(", ");
                return refuse(format!("remove {name}; the parameters are: {known}"));
            };
            let value = match (&field.kind, &json) {
                (_, Json::Null) => None,
                (FieldKind::Text, Json::String(text)) => Some(Value::Text(text.as_str().into())),
                (FieldKind::Bool, Json::Bool(value)) => Some(Value::Bool(*value)),
                (FieldKind::Number, Json::Number(number)) => number.as_f64().map(Value::Number),
                (FieldKind::Date, Json::Number(date)) if date.is_i64() => {
                    date.as_i64().map(Value::Date)
                }
                (FieldKind::Ref(target), Json::String(id))
                    if document.get(id).is_some_and(|r| r.type_name == *target) =>
                {
                    Some(Value::Ref(id.as_str().into()))
                }
                (kind, _) => {
                    let expected = expected(kind);
                    return refuse(format!("{name} must be {expected}, not {json}"));
                }
            };
            read.insert(name.into(), value);
        }
        for (name, field) in &self.params {
            if field.required && read.get(name).is_none_or(Option::is_none) {
                return refuse(format!("add {name}: {}", expected(&field.kind)));
            }
        }
        Ok(read)
    }
}

pub(crate) fn expected(kind: &FieldKind) -> String {
    match kind {
        FieldKind::Ref(target) => format!("the id of an existing {target}"),
        kind => kind.to_string(),
    }
}

/// Finds the relation type with this name, or creates it. `None` for an empty name.
pub(crate) fn relation_type(
    name: &str,
    document: &Document,
    permissions: &Permissions,
    operations: &mut Vec<Operation>,
) -> Result<Option<Id>, Error> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    // Otherwise the answer would tell which names exist.
    permissions.check_read("relation-type")?;
    let mut types = document.list("relation-type", &Fields::new())?;
    let written = |found: &Record| found.text("name").unwrap_or_default().trim().to_owned();
    types.retain(|found| written(found).to_lowercase() == name.to_lowercase());
    // The first one, by id, if none is written the same: so the choice never changes.
    if let Some(found) = types.iter().min_by_key(|found| written(found) != name) {
        return Ok(Some(found.id.clone()));
    }
    let id = relation_type_id(name, document)?;
    let fields = [("name".into(), Value::Text(name.into()))].into();
    operations.push(create("relation-type", id.clone(), fields));
    Ok(Some(id))
}

/// From the name in lowercase, so the same type made on two computers is one: this can never
/// change. A random one if the last to have it, even if deleted, is a type with another name or a
/// record of another kind.
pub(crate) fn relation_type_id(name: &str, document: &Document) -> Result<Id, Error> {
    let plain = |name: &str| name.trim().to_lowercase();
    let name = plain(name);
    // FNV-1a with 128 bits, in the form of a UUID (version 8).
    let hash = name.bytes().fold(
        0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128,
        |hash, byte| (hash ^ u128::from(byte)).wrapping_mul(0x0100_0000_0000_0000_0000_013b),
    );
    let hash = format!("{hash:032x}");
    let id: Id = format!(
        "{}-{}-8{}-8{}-{}",
        &hash[..8],
        &hash[8..12],
        &hash[13..16],
        &hash[17..20],
        &hash[20..]
    )
    .into();
    let same = document.marked().get(&id).is_none_or(|known| {
        let known_name = known.fields.get("name").map(|(value, _)| value);
        *known.type_name == *"relation-type"
            && matches!(known_name, Some(Some(Value::Text(known))) if plain(known) == name)
    });
    if same { Ok(id) } else { new_id() }
}

pub(crate) fn create(type_name: &str, id: Id, fields: Fields) -> Operation {
    Operation::Create {
        type_name: type_name.into(),
        id: Some(id),
        fields,
    }
}

fn add_concept(project: Id, concept: Id) -> Operation {
    let id = membership(&project, &concept);
    let ends = [("project", project), ("concept", concept)];
    let ends = ends.map(|(name, id)| (name.into(), Value::Ref(id)));
    create("membership", id, ends.into())
}

/// The id the core derives from the key.
pub(crate) fn membership(project: &str, concept: &str) -> Id {
    format!("membership:{project}:{concept}").into()
}

/// A random UUID (version 4). SQLite takes its randomness from the system.
pub(crate) fn new_id() -> Result<Id, Error> {
    let uuid = "SELECT lower(format('%s-%s-4%s-%s%s-%s',
        hex(randomblob(4)), hex(randomblob(2)), substr(hex(randomblob(2)), 2),
        substr('89ab', 1 + (random() & 3), 1), substr(hex(randomblob(2)), 2),
        hex(randomblob(6))))";
    let id: String = Connection::open_in_memory()?.query_row(uuid, [], |row| row.get(0))?;
    Ok(id.into())
}

#[cfg(test)]
pub(crate) mod tests;
