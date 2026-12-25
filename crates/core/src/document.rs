use crate::{
    Error, ErrorCode, Field, FieldKind, Fields, Id, Name, Permissions, Record, RecordType, Value,
};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    sync::Arc,
    vec::Vec,
};
use core::mem;

#[derive(Clone, Debug)]
pub enum Operation {
    Create {
        type_name: Name,
        /// Can be left out for a type with a key.
        id: Option<Id>,
        fields: Fields,
    },
    /// Changes only the given fields; `None` clears an optional one.
    Update {
        id: Id,
        fields: BTreeMap<Name, Option<Value>>,
    },
    Delete {
        id: Id,
    },
}

/// Who made a change. The host sets it, so nobody can claim to be someone else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Author {
    Person,
    Plugin(Name),
    Agent(Name),
}

/// Writing that is one undo step however many times it is saved, such as from entering a field to
/// leaving it. Each one made is different from all the others.
#[derive(Clone, Debug, Default)]
pub struct Visit(Arc<()>);

impl PartialEq for Visit {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The records a step changed, as they are on its other side; `None` if missing there.
type Changes = BTreeMap<Id, Option<Arc<Record>>>;

/// What can change in the records of a type: one of their fields or, without one, which there are.
pub type Part = (Name, Option<Name>);

/// One entry of undo or redo.
#[derive(Debug)]
pub struct Step {
    pub author: Author,
    /// The name of the command that made the change.
    pub command: Name,
    visit: Option<Visit>,
    changes: Changes,
}

impl Step {
    /// The records it created, changed, or deleted, also through references.
    pub fn ids(&self) -> impl Iterator<Item = &Id> {
        self.changes.keys()
    }
}

#[derive(Debug)]
pub struct Document {
    types: BTreeMap<Name, RecordType>,
    records: BTreeMap<Id, Arc<Record>>,
    by_type: BTreeMap<Name, BTreeSet<Id>>,
    /// The records with a reference to each id.
    referrers: BTreeMap<Id, BTreeSet<Id>>,
    revisions: BTreeMap<Part, u64>,
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl Document {
    /// Opens saved records, with the declarations of the plugin record types saved beside them.
    /// Fails on the first problem, so that data the core can't read is never dropped.
    pub fn open(
        types: impl IntoIterator<Item = (Name, RecordType)>,
        records: impl IntoIterator<Item = Record>,
    ) -> Result<Self, Error> {
        let mut document = Self {
            types: nesso_types(),
            ..Self::empty()
        };
        for (name, declared) in types {
            document.declare(name, declared)?;
        }
        for record in records {
            let id = record.id.clone();
            document.check_new(&record).map_err(|error| {
                Error::new(error.code, format!("Record {id:?}: {}", error.message))
            })?;
            document.set(&id, Some(record.into()));
        }
        document.check_links(document.records.values())?;
        Ok(document)
    }

    /// Without even Nesso's record types: only to stand in for a document that is elsewhere.
    fn empty() -> Self {
        Self {
            types: BTreeMap::new(),
            records: BTreeMap::new(),
            by_type: BTreeMap::new(),
            referrers: BTreeMap::new(),
            revisions: BTreeMap::new(),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Adds a plugin's record type, under its full name. A declaration can be replaced only while
    /// it has no records: they would have to be converted first.
    pub fn declare(&mut self, name: Name, declared: RecordType) -> Result<(), Error> {
        self.check_declaration(&name, &declared)?;
        if self.types.get(&name) == Some(&declared) {
            return Ok(());
        }
        // Undo and redo can't bring back records of the old declaration, nor go past them.
        for history in [&mut self.undo, &mut self.redo] {
            let last = history.iter().rposition(|step| {
                let mut records = step.changes.values().flatten();
                records.any(|record| record.type_name == name)
            });
            history.drain(..last.map_or(0, |last| last + 1));
        }
        self.types.insert(name, declared);
        Ok(())
    }

    /// Whether [`declare`](Self::declare) would accept it, to know before declaring several.
    pub fn check_declaration(&self, name: &str, declared: &RecordType) -> Result<(), Error> {
        declared.check(name)?;
        if self.by_type.contains_key(name) && self.types.get(name) != Some(declared) {
            return Err(Error::new(
                ErrorCode::RecordTypeInUse,
                format!(
                    "The declaration of {name} can't change while it has records; convert or \
                     delete them first"
                ),
            ));
        }
        Ok(())
    }

    /// Whether the records and the declarations are the same, whatever the undo history.
    pub fn same_data(&self, other: &Self) -> bool {
        self.types == other.types && self.records == other.records
    }

    pub fn get(&self, id: &str) -> Option<&Arc<Record>> {
        self.records.get(id)
    }

    /// The records of a type whose fields equal the filter's, by id. With a reference in the
    /// filter, it visits only the records that point there.
    pub fn list(&self, type_name: &str, filter: &Fields) -> Result<Vec<Arc<Record>>, Error> {
        let declared = self.record_type(type_name)?;
        for (name, value) in filter {
            declared.check_value(type_name, name, value)?;
        }
        let ids = filter
            .values()
            .find_map(|value| match value {
                Value::Ref(id) => Some(self.referrers.get(id)),
                _ => None,
            })
            .unwrap_or_else(|| self.by_type.get(type_name));
        Ok(ids
            .into_iter()
            .flatten()
            .map(|id| &self.records[id])
            .filter(|record| {
                let mut filter = filter.iter();
                *record.type_name == *type_name
                    && filter.all(|(name, value)| record.fields.get(name) == Some(value))
            })
            .cloned()
            .collect())
    }

    /// A count that grows when this changes, so a view knows when to redraw. Creating or deleting a
    /// record doesn't count for its fields.
    pub fn revision(&self, part: &Part) -> u64 {
        self.revisions.get(part).copied().unwrap_or_default()
    }

    /// The only way to change records: as one undo step, or not at all if `change` fails. Returns
    /// what `change` returned, and the ids of every record it created, changed, or deleted, also
    /// through references.
    ///
    /// With a `visit`, it joins the last step if that is of the same visit, author, and command.
    ///
    /// `change` owns the transaction, with the document in it, and gives it back: a script's
    /// functions can't borrow it.
    pub fn transaction<T, E>(
        &mut self,
        author: Author,
        command: Name,
        visit: Option<Visit>,
        change: impl FnOnce(Transaction) -> (Transaction, Result<T, E>),
    ) -> Result<(T, Vec<Id>), E> {
        let (transaction, result) = change(Transaction {
            document: mem::replace(self, Self::empty()),
            changes: Changes::new(),
        });
        *self = transaction.document;
        let mut changes = transaction.changes;
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                self.restore(changes);
                return Err(error);
            }
        };
        self.keep_changed(&mut changes);
        let ids: Vec<Id> = changes.keys().cloned().collect();
        if ids.is_empty() {
            return Ok((value, ids));
        }
        self.count(&changes);
        self.redo.clear();
        let same = |last: &mut Step| {
            visit.is_some()
                && last.visit == visit
                && last.author == author
                && last.command == command
        };
        if let Some(last) = self.undo.pop_if(same) {
            // Its records win: they are the ones from before the visit.
            changes.extend(last.changes);
            self.keep_changed(&mut changes);
        }
        if !changes.is_empty() {
            self.undo.push(Step {
                author,
                command,
                visit,
                changes,
            });
        }
        Ok((value, ids))
    }

    /// Leaves out the records that are equal to what they were.
    fn keep_changed(&mut self, changes: &mut Changes) {
        changes.retain(|id, before| {
            let changed = self.records.get(id) != before.as_ref();
            if !changed {
                // Equal isn't always the same: 0 and -0 are equal numbers.
                self.set(id, before.take());
            }
            changed
        });
    }

    /// The step that [`undo`](Self::undo) would take back.
    pub fn next_undo(&self) -> Option<&Step> {
        self.undo.last()
    }

    /// The step that [`redo`](Self::redo) would apply again.
    pub fn next_redo(&self) -> Option<&Step> {
        self.redo.last()
    }

    /// Takes back the last step and returns its step, if there was one.
    pub fn undo(&mut self) -> Option<&Step> {
        let step = self.undo.pop()?;
        let step = self.reverse(step);
        self.redo.push(step);
        self.redo.last()
    }

    /// Applies the last undone step again and returns its step, if there was one.
    pub fn redo(&mut self) -> Option<&Step> {
        let step = self.redo.pop()?;
        let step = self.reverse(step);
        self.undo.push(step);
        self.undo.last()
    }

    /// Checks a record to add, saved or new, except for what depends on other records.
    fn check_new(&self, record: &Record) -> Result<(), Error> {
        let Record {
            id,
            type_name,
            version,
            fields,
        } = record;
        let declared = self.record_type(type_name)?;
        if *version != declared.version {
            return Err(Error::new(
                ErrorCode::WrongVersion,
                format!(
                    "{type_name} has version {version}, but the declared one is {}; convert it \
                     first",
                    declared.version
                ),
            ));
        }
        declared.check_fields(type_name, fields)?;
        declared.check_id(type_name, id, fields)?;
        if self.records.contains_key(id) {
            return Err(Error::new(
                ErrorCode::AlreadyExists,
                format!("{type_name} {id} already exists; use it as it is, or update it"),
            ));
        }
        Ok(())
    }

    /// Every declaration, Nesso's own included.
    pub fn types(&self) -> impl Iterator<Item = (&Name, &RecordType)> {
        self.types.iter()
    }

    /// The declaration of a record type, Nesso's own included.
    pub fn record_type(&self, name: &str) -> Result<&RecordType, Error> {
        self.types.get(name).ok_or_else(|| {
            Error::new(
                ErrorCode::UnknownRecordType,
                format!("Unknown record type {name}; check the name, or install its plugin"),
            )
        })
    }

    fn run(
        &mut self,
        operation: Operation,
        permissions: &Permissions,
        changes: &mut Changes,
    ) -> Result<(), Error> {
        match operation {
            Operation::Create {
                type_name,
                id,
                fields,
            } => {
                permissions.check_write(&type_name)?;
                let declared = self.record_type(&type_name)?;
                let id = id
                    .or_else(|| declared.key_id(&type_name, &fields))
                    .unwrap_or_default();
                let record = Record {
                    id: id.clone(),
                    version: declared.version,
                    type_name,
                    fields,
                };
                self.check_new(&record)?;
                self.change(id, Some(record), changes);
            }
            Operation::Update { id, fields } => {
                let mut record = Record::clone(self.find(&id)?);
                let type_name = &record.type_name;
                permissions.check_write(type_name)?;
                let declared = self.record_type(type_name)?;
                for (name, value) in fields {
                    declared.field(type_name, &name)?;
                    if declared.key.contains(&name) && record.fields.get(&name) != value.as_ref() {
                        return Err(Error::new(
                            ErrorCode::KeyField,
                            format!(
                                "{type_name}: {name} identifies the record and can't change; \
                                 delete it and create another"
                            ),
                        ));
                    }
                    match value {
                        Some(value) => record.fields.insert(name, value),
                        None => record.fields.remove(&name),
                    };
                }
                declared.check_fields(type_name, &record.fields)?;
                self.change(id, Some(record), changes);
            }
            // Already deleted by this batch, for example with the concept it belonged to.
            Operation::Delete { id }
                if changes.contains_key(&id) && !self.records.contains_key(&id) => {}
            Operation::Delete { id } => {
                permissions.check_write(&self.find(&id)?.type_name)?;
                self.delete(id, changes);
            }
        }
        Ok(())
    }

    fn find(&self, id: &str) -> Result<&Arc<Record>, Error> {
        self.records.get(id).ok_or_else(|| {
            Error::new(
                ErrorCode::NotFound,
                format!("There is no record {id:?}; it may have been deleted"),
            )
        })
    }

    /// Deletes a record and follows the references to it.
    fn delete(&mut self, id: Id, changes: &mut Changes) {
        let mut targets = Vec::from([id]);
        while let Some(target) = targets.pop() {
            self.change(target.clone(), None, changes);
            let points = |value: &Value| matches!(value, Value::Ref(id) if *id == target);
            for id in self.referrers.get(&target).cloned().unwrap_or_default() {
                let mut record = Record::clone(&self.records[&id]);
                let declared = &self.types[&record.type_name].fields;
                let mut fields = record.fields.iter();
                if fields.any(|(name, value)| points(value) && declared[name].required) {
                    targets.push(id);
                } else {
                    record.fields.retain(|_, value| !points(value));
                    self.change(id, Some(record), changes);
                }
            }
        }
    }

    fn change(&mut self, id: Id, record: Option<Record>, changes: &mut Changes) {
        let before = self.set(&id, record.map(Arc::new));
        changes.entry(id).or_insert(before);
    }

    /// The only place that writes a record; returns what it replaced.
    fn set(&mut self, id: &Id, record: Option<Arc<Record>>) -> Option<Arc<Record>> {
        let before = self.records.remove(id);
        if let Some(before) = &before {
            for target in before.references() {
                unlink(&mut self.referrers, target, id);
            }
            unlink(&mut self.by_type, &before.type_name, id);
        }
        if let Some(record) = record {
            for target in record.references() {
                let ids = self.referrers.entry(target.clone()).or_default();
                ids.insert(id.clone());
            }
            let ids = self.by_type.entry(record.type_name.clone()).or_default();
            ids.insert(id.clone());
            self.records.insert(id.clone(), record);
        }
        before
    }

    fn restore(&mut self, changes: Changes) {
        for (id, before) in changes {
            self.set(&id, before);
        }
    }

    /// Puts back what a step changed, and turns it into the step that does the opposite.
    fn reverse(&mut self, mut step: Step) -> Step {
        for (id, record) in &mut step.changes {
            *record = self.set(id, record.take());
        }
        self.count(&step.changes);
        step
    }

    fn count(&mut self, changes: &Changes) {
        let mut count = |record: &Record, field| {
            let part = (record.type_name.clone(), field);
            *self.revisions.entry(part).or_default() += 1;
        };
        for (id, before) in changes {
            match (before, self.records.get(id)) {
                (Some(before), Some(after)) if before.type_name == after.type_name => {
                    for name in self.types[&after.type_name].fields.keys() {
                        if before.fields.get(name) != after.fields.get(name) {
                            count(after, Some(name.clone()));
                        }
                    }
                }
                (before, after) => {
                    let records = before.iter().chain(after);
                    records.for_each(|record| count(record, None));
                }
            }
        }
    }

    /// Checks what depends on other records: references, and the rules about relations.
    fn check_links<'a>(
        &'a self,
        records: impl Iterator<Item = &'a Arc<Record>>,
    ) -> Result<(), Error> {
        let mut sources = BTreeSet::new();
        for record in records {
            let Record { id, type_name, .. } = &**record;
            for (name, field) in &self.types[type_name].fields {
                if let FieldKind::Ref(wanted) = &field.kind
                    && let Some(target) = record.reference(name)
                    && self.records.get(target).map(|found| &found.type_name) != Some(wanted)
                {
                    return Err(Error::new(
                        ErrorCode::MissingReference,
                        format!(
                            "{type_name} {id}: {name} points to {target:?}, which is not an \
                             existing {wanted}"
                        ),
                    ));
                }
            }
            if **type_name == *"relation" {
                let source = record.reference("source");
                if source == record.reference("target") {
                    return Err(Error::new(
                        ErrorCode::SelfRelation,
                        format!("Relation {id} connects a concept to itself; choose another one"),
                    ));
                }
                sources.extend(source);
            }
        }
        // Each concept once, however many of its relations changed.
        let mut identical = Vec::new();
        for source in sources {
            let mut relations = BTreeMap::<_, Vec<&str>>::new();
            for id in &self.referrers[source] {
                let record = &self.records[id];
                if *record.type_name == *"relation" && record.reference("source") == Some(source) {
                    let ends = ["target", "type"].map(|name| record.reference(name));
                    relations.entry(ends).or_default().push(id);
                }
            }
            let twins = relations.into_values().filter(|ids| ids.len() > 1);
            identical.extend(twins.map(|ids| ids.join(" and ")));
        }
        if identical.is_empty() {
            return Ok(());
        }
        Err(Error::new(
            ErrorCode::IdenticalRelations,
            format!(
                "These relations would connect the same concepts with the same type, or both \
                 without one: {}. Change or delete all but one of each",
                identical.join("; ")
            ),
        ))
    }
}

/// Changes being made as one undo step: see [`Document::transaction`]. Each batch sees those before
/// it.
pub struct Transaction {
    document: Document,
    changes: Changes,
}

impl Transaction {
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Applies these operations in full or not at all. References are checked once they are
    /// complete, so a record can be created before the one it points to.
    ///
    /// `permissions` cover the records the operations name. What a deletion takes with it through
    /// references is always allowed.
    pub fn apply(
        &mut self,
        operations: Vec<Operation>,
        permissions: &Permissions,
    ) -> Result<(), Error> {
        let document = &mut self.document;
        let mut changes = Changes::new();
        let result = operations
            .into_iter()
            .try_for_each(|operation| document.run(operation, permissions, &mut changes))
            .and_then(|()| {
                let changed = changes.keys().filter_map(|id| document.records.get(id));
                document.check_links(changed)
            });
        if let Err(error) = result {
            document.restore(changes);
            return Err(error);
        }
        for (id, before) in changes {
            self.changes.entry(id).or_insert(before);
        }
        Ok(())
    }
}

fn unlink(index: &mut BTreeMap<Arc<str>, BTreeSet<Id>>, key: &str, id: &Id) {
    if let Some(ids) = index.get_mut(key) {
        ids.remove(id);
        if ids.is_empty() {
            index.remove(key);
        }
    }
}

/// The record types that mean something to Nesso. Any change to them needs a new version.
pub fn nesso_types() -> BTreeMap<Name, RecordType> {
    let field = |name: &str, kind, required| (Name::from(name), Field { kind, required });
    let reference = |target: &str| FieldKind::Ref(target.into());
    let name = || field("name", FieldKind::Text, true);
    let note = || field("note", FieldKind::Text, false);
    // Only for sorting: lower comes first, and what has none goes last.
    let order = || field("order", FieldKind::Number, false);
    let declare = |name: &str, fields: &[(Name, Field)], key: &[&str]| {
        let declared = RecordType {
            version: 1,
            fields: fields.iter().cloned().collect(),
            key: key.iter().map(|&name| name.into()).collect(),
        };
        (name.into(), declared)
    };
    BTreeMap::from([
        declare("concept", &[name(), note()], &[]),
        declare("relation-type", &[name()], &[]),
        declare(
            "relation",
            &[
                field("source", reference("concept"), true),
                field("target", reference("concept"), true),
                field("type", reference("relation-type"), false),
            ],
            &[],
        ),
        declare("group", &[name(), order()], &[]),
        declare(
            "project",
            &[
                name(),
                note(),
                order(),
                field("group", reference("group"), false),
                field("pinned", FieldKind::Bool, false),
            ],
            &[],
        ),
        declare(
            "membership",
            &[
                field("project", reference("project"), true),
                field("concept", reference("concept"), true),
            ],
            &["project", "concept"],
        ),
    ])
}

#[cfg(test)]
mod properties;
#[cfg(test)]
mod tests;
