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

mod marks;
mod merge;

pub use marks::{Computer, Mark, Marked, Note, Originals, Seen, Version};
pub use merge::Merged;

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
    /// Takes a note written on two computers as it is now, so its [`Record::originals`] go.
    Accept {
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

#[derive(Debug)]
pub struct Document {
    /// The one it is open on.
    computer: Computer,
    seen: Seen,
    /// The highest time in what it has.
    latest: i64,
    types: BTreeMap<Name, RecordType>,
    /// All that was ever written, from which `records` follow.
    marked: BTreeMap<Id, Marked>,
    /// The records whose marked values have a reference to each id.
    pointers: BTreeMap<Id, BTreeSet<Id>>,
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
    ///
    /// They count as written now on this computer. To open what has its marks already, merge it into
    /// an empty document.
    pub fn open(
        computer: Computer,
        types: impl IntoIterator<Item = (Name, RecordType)>,
        records: impl IntoIterator<Item = Record>,
    ) -> Result<Self, Error> {
        let mut document = Self {
            computer,
            types: nesso_types(),
            ..Self::empty()
        };
        for (name, declared) in types {
            document.declare(0, name, declared)?;
        }
        for record in records {
            let id = record.id.clone();
            document.check_new(&record).map_err(|error| {
                Error::new(error.code, format!("Record {id:?}: {}", error.message))
            })?;
            document.set(&id, Some(record.into()));
        }
        document.check_links(document.records.values())?;
        let created = document.records.keys().map(|id| (id.clone(), None));
        let created: Changes = created.collect();
        if !created.is_empty() {
            let mark = document.next_mark(0);
            document.mark(&created, &mark);
        }
        Ok(document)
    }

    /// Without even Nesso's record types: only to stand in for a document that is elsewhere.
    fn empty() -> Self {
        Self {
            computer: "".into(),
            seen: Seen::new(),
            latest: 0,
            types: BTreeMap::new(),
            marked: BTreeMap::new(),
            pointers: BTreeMap::new(),
            records: BTreeMap::new(),
            by_type: BTreeMap::new(),
            referrers: BTreeMap::new(),
            revisions: BTreeMap::new(),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Adds a plugin's record type, under its full name. A declaration can be replaced only while
    /// it has no records: they would have to be converted first. Those hidden because of what was
    /// deleted elsewhere are then deleted for good. Returns the ids of the records to save, as in
    /// [`transaction`](Self::transaction).
    pub fn declare(
        &mut self,
        now: i64,
        name: Name,
        declared: RecordType,
    ) -> Result<Vec<Id>, Error> {
        self.check_declaration(&name, &declared)?;
        if self.types.get(&name) == Some(&declared) {
            return Ok(Vec::new());
        }
        // Undo and redo can't bring back records of the old declaration, nor go past them.
        self.drop_steps(|step| {
            let mut records = step.changes.values().flatten();
            records.any(|record| record.type_name == name)
        });
        let ids = self.forget(&name, now);
        self.types.insert(name, declared);
        Ok(ids.into_iter().collect())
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
    /// what `change` returned, and the ids of every record to save: those it created, changed, or
    /// deleted, also through references, or whose marked values it changed.
    ///
    /// With a `visit`, it joins the last step if that is of the same visit, author, and command.
    ///
    /// `change` owns the transaction, with the document in it, and gives it back: a script's
    /// functions can't borrow it.
    ///
    /// `now` is the time of the clock, in milliseconds since 1970 UTC.
    pub fn transaction<T, E>(
        &mut self,
        now: i64,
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
                self.swap(&mut changes);
                return Err(error);
            }
        };
        self.keep_changed(&mut changes);
        if changes.is_empty() {
            return Ok((value, Vec::new()));
        }
        let ids = self.settle(&changes, now);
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

    /// Takes back the last step, if there is one, and returns the ids of the records to save. If a
    /// merge made it invalid it changes nothing, and forgets that step and the ones before it,
    /// which it was made on.
    pub fn undo(&mut self, now: i64) -> Result<Vec<Id>, Error> {
        let Some(mut step) = self.undo.pop() else {
            return Ok(Vec::new());
        };
        let ids = self.reverse(&mut step, now);
        let ids = ids.inspect_err(|_| self.undo.clear())?;
        self.redo.push(step);
        Ok(ids)
    }

    /// Applies the last undone step again, with the rules of [`undo`](Self::undo).
    pub fn redo(&mut self, now: i64) -> Result<Vec<Id>, Error> {
        let Some(mut step) = self.redo.pop() else {
            return Ok(Vec::new());
        };
        let ids = self.reverse(&mut step, now);
        let ids = ids.inspect_err(|_| self.redo.clear())?;
        self.undo.push(step);
        Ok(ids)
    }

    /// Checks a record to add, saved or new, except for what depends on other records.
    fn check_new(&self, record: &Record) -> Result<(), Error> {
        let Record {
            id,
            type_name,
            version,
            fields,
            originals: _,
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
        self.check_id_type(id, type_name)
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
                    originals: Originals::new(),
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
            Operation::Accept { id } => {
                let mut record = Record::clone(self.find(&id)?);
                permissions.check_write(&record.type_name)?;
                record.originals.clear();
                self.change(id, Some(record), changes);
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

    /// Puts these in place of what is there, which they become.
    fn swap(&mut self, changes: &mut Changes) {
        for (id, record) in changes {
            *record = self.set(id, record.take());
        }
    }

    /// Puts back what a step changed, and turns it into the step that does the opposite.
    fn reverse(&mut self, step: &mut Step, now: i64) -> Result<Vec<Id>, Error> {
        self.swap(&mut step.changes);
        // Also those that point to what goes away: a merge can have added some.
        let ids = step.changes.keys();
        let gone = ids.clone().filter(|id| !self.records.contains_key(*id));
        let left = gone.filter_map(|id| self.referrers.get(id)).flatten();
        let ids = ids.chain(left).filter_map(|id| self.records.get(id));
        if let Err(error) = self.check_links(ids) {
            self.swap(&mut step.changes);
            return Err(Error::new(
                ErrorCode::OutdatedStep,
                format!(
                    "{} can't be undone or redone after what arrived from another computer; make \
                     the change by hand. {}",
                    step.command, error.message
                ),
            ));
        }
        Ok(self.settle(&step.changes, now))
    }

    /// After a change made here: counts it, marks it, and returns the ids of the records to save.
    fn settle(&mut self, changes: &Changes, now: i64) -> Vec<Id> {
        self.count(changes);
        // Whoever makes again what was deleted by itself knew it.
        for id in changes.iter().filter(|it| it.1.is_none()).map(|it| it.0) {
            if self.records.contains_key(id)
                && let Some(marked) = self.marked.get_mut(id)
                && marks::unseen(&marked.changed, &marked.deleted)
                    .next()
                    .is_none()
            {
                marks::join_seen(&mut marked.restored, marked.deleted.clone());
            }
        }
        let mark = self.next_mark(now);
        let mut ids = self.mark(changes, &mark);
        ids.extend(changes.keys().cloned());
        ids.into_iter().collect()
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
                        let originals = &**name == "note" && before.originals != after.originals;
                        if originals || before.fields.get(name) != after.fields.get(name) {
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
                    return Err(self_relation(id));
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
            document.swap(&mut changes);
            return Err(error);
        }
        for (id, before) in changes {
            self.changes.entry(id).or_insert(before);
        }
        Ok(())
    }
}

fn self_relation(id: &str) -> Error {
    let message = format!("Relation {id} connects a concept to itself; choose another one");
    Error::new(ErrorCode::SelfRelation, message)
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
mod computers;
#[cfg(test)]
mod properties;
#[cfg(test)]
mod tests;
