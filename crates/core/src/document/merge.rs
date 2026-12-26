//! The document as it follows from the marked values, by rules equal on every computer, and what
//! keeps the two the same after a change made here or elsewhere.

use super::{
    Changes, Document, Step,
    marks::{Computer, Mark, Marked, Note, Seen, is_note, join_seen, unseen},
};
use crate::{Error, ErrorCode, FieldKind, Fields, Id, Name, Record, Value, record::MAX_DATE};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    sync::Arc,
    vec::Vec,
};

/// How far ahead, in milliseconds, what arrives can be dated. Everything written after it is later
/// still, so one clock far ahead would take all the others with it.
const YEAR: i64 = 366 * 24 * 60 * 60 * 1000;

/// What a merge did.
#[derive(Debug, Default)]
pub struct Merged {
    /// The records to save, as in [`Document::transaction`].
    pub ids: Vec<Id>,
    /// Those that had been deleted and are there again, with the computer that had changed them
    /// without knowing. What hangs from them came back too. Not those that someone who knew made
    /// again, such as by undoing.
    pub returned: Vec<(Id, Computer)>,
}

impl Document {
    /// Joins what other computers wrote, or refuses all of it. It makes no undo step, and drops
    /// those that would take back something of what it changes.
    ///
    /// `seen` says up to when this has all that each computer wrote, together with what arrived
    /// before. So what one sends must arrive in order, unless it is everything it has.
    ///
    /// `now` is the time of the clock, or `None` for what this computer itself had saved. Whatever
    /// the document accepts in any other way must pass here too, or it wouldn't open again.
    pub fn merge(
        &mut self,
        now: Option<i64>,
        seen: &Seen,
        sent: BTreeMap<Id, Marked>,
    ) -> Result<Merged, Error> {
        let latest = sent.values().map(Marked::latest);
        let latest = latest.chain(seen.values().copied()).max();
        let latest = latest.unwrap_or_default();
        if latest > now.map_or(MAX_DATE as i64, |now| now.saturating_add(YEAR)) {
            let message = "What arrived is dated more than a year ahead. If the clock of this \
                           computer is wrong, correct it and try again. If it was that of the \
                           computer that wrote it, correcting it isn't enough: what it wrote keeps \
                           its date, and is still refused";
            return Err(Error::new(ErrorCode::InvalidValue, message.into()));
        }
        let mut values = BTreeMap::new();
        for (id, sent) in sent {
            let refuse =
                |error: Error| Error::new(error.code, format!("Record {id:?}: {}", error.message));
            self.check_id_type(&id, &sent.type_name).map_err(refuse)?;
            let known = self.marked.get(&id);
            let mut joined =
                known.map_or_else(|| Marked::new(sent.type_name.clone()), Marked::clone);
            joined.join(sent);
            if known != Some(&joined) {
                self.check_marked(&id, &joined).map_err(refuse)?;
                values.insert(id, joined);
            }
        }

        let known = |id: &Id| values.get(id).or_else(|| self.marked.get(id));
        for id in values.keys() {
            self.check_targets(id, known)?;
            if !self.marked.contains_key(id) {
                let mut pointers = self.pointers.get(id).into_iter().flatten();
                pointers.try_for_each(|id| self.check_targets(id, known))?;
            }
        }

        self.latest = self.latest.max(latest);
        join_seen(&mut self.seen, seen.clone());
        let mut touched: BTreeSet<Id> = values.keys().cloned().collect();
        let mut above = Vec::new();
        for (id, marked) in &values {
            above.push(id.clone());
            above.extend(self.required(marked).cloned());
        }
        let mut gone = self.above(above);
        let mut dead = BTreeSet::new();
        gone.retain(|id| {
            let known = &self.marked[id];
            let restored = &values.get(id).unwrap_or(known).restored;
            unseen(&known.deleted, restored).next().is_some()
                && self.kept_by(id, &mut dead).is_none()
        });
        let mut changes = self.put(values, &Changes::new());
        changes.retain(|id, given| self.records.get(id) != given.as_ref());
        self.swap(&mut changes);
        self.count(&changes);
        touched.extend(changes.into_keys());
        self.drop_steps(|step| step.changes.keys().any(|id| touched.contains(id)));
        let returned = gone.into_iter().filter(|id| self.records.contains_key(id));
        let returned = returned.filter_map(|id| {
            let computer = self.kept_by(&id, &mut BTreeSet::new())?;
            Some((id.clone(), computer.clone()))
        });
        Ok(Merged {
            returned: returned.collect(),
            ids: touched.into_iter().collect(),
        })
    }

    /// Every record with its marks, also those that aren't in the document.
    pub fn marked(&self) -> &BTreeMap<Id, Marked> {
        &self.marked
    }

    /// Up to when this has all that each computer wrote.
    pub fn seen(&self) -> &Seen {
        &self.seen
    }

    /// Drops the undo and redo steps up to the last one like this: they can't go past it.
    pub(super) fn drop_steps(&mut self, like: impl Fn(&Step) -> bool) {
        for history in [&mut self.undo, &mut self.redo] {
            let last = history.iter().rposition(&like);
            history.drain(..last.map_or(0, |last| last + 1));
        }
    }

    /// Deletes for good the records of a type, of which none is in the document: only that they
    /// were deleted is kept, without values that a new declaration may not allow. What only they
    /// kept stays. Returns the records to save.
    pub(super) fn forget(&mut self, type_name: &Name, now: i64) -> BTreeSet<Id> {
        let of_type = self.marked.iter().filter(|it| it.1.type_name == *type_name);
        let ids: BTreeSet<Id> = of_type.map(|(id, _)| id.clone()).collect();
        if ids.is_empty() {
            return ids;
        }
        let mark = self.next_mark(now);
        let mut empty = Marked::new(type_name.clone());
        empty.deleted = self.seen.clone();
        let values = ids.iter().map(|id| (id.clone(), empty.clone()));
        let mut wrong = self.put(values.collect(), &Changes::new());
        wrong.retain(|id, given| self.records.get(id) != given.as_ref());
        let mut touched = self.mark(&wrong, &mark);
        touched.extend(ids);
        touched
    }

    /// An id belongs for ever to the type that had it first, also once deleted.
    pub(super) fn check_id_type(&self, id: &str, type_name: &str) -> Result<(), Error> {
        match self.marked.get(id) {
            Some(known) if *known.type_name != *type_name => Err(Error::new(
                ErrorCode::AlreadyExists,
                format!(
                    "{id} was already the id of a {}; use another",
                    known.type_name
                ),
            )),
            _ => Ok(()),
        }
    }

    /// Checks what doesn't depend on other records.
    fn check_marked(&self, id: &str, marked: &Marked) -> Result<(), Error> {
        let type_name = &marked.type_name;
        let declared = self.record_type(type_name)?;
        let noted = is_note(type_name, "note") && declared.fields.contains_key("note");
        if !noted && marked.note != Note::default() || noted && marked.fields.contains_key("note") {
            let message = format!("{type_name}: a note arrived where it can't be; send it again");
            return Err(Error::new(ErrorCode::InvalidValue, message));
        }
        let mut fields = Fields::new();
        for (name, (value, _)) in &marked.fields {
            let field = declared.field(type_name, name)?;
            if let Some(value) = value {
                declared.check_value(type_name, name, value)?;
                fields.insert(name.clone(), value.clone());
            } else if field.required {
                let message = format!("{type_name} needs {name}: {}", field.kind);
                return Err(Error::new(ErrorCode::MissingField, message));
            }
        }
        // Some of its values can still be on their way. One that a new declaration deleted for good
        // can have an id of the old one.
        if self.complete(marked) && !marked.changed.is_empty() {
            declared.check_id(type_name, id, &fields)?;
            if is_relation(marked) && marked.value("source") == marked.value("target") {
                return Err(super::self_relation(id));
            }
        }
        Ok(())
    }

    /// Checks that what a record points to, if known, is of the right type.
    pub(super) fn check_targets<'a>(
        &self,
        id: &Id,
        known: impl Fn(&Id) -> Option<&'a Marked>,
    ) -> Result<(), Error> {
        let Some(marked) = known(id) else {
            return Ok(());
        };
        for (name, field) in &self.types[&marked.type_name].fields {
            if let FieldKind::Ref(wanted) = &field.kind
                && let Some(target) = reference(marked, name)
                && let Some(found) = known(target)
                && found.type_name != *wanted
            {
                let message = format!("Record {id:?}: {name} points to {target:?}, not a {wanted}");
                return Err(Error::new(ErrorCode::MissingReference, message));
            }
        }
        Ok(())
    }

    /// Writes with one mark what became of the records in `changes`, until the marked values give
    /// exactly the document. So what would show up by itself is deleted, such as an identical
    /// relation that was hidden, and what would go is kept. Returns the records it marked.
    pub(super) fn mark(&mut self, changes: &Changes, mark: &Mark) -> BTreeSet<Id> {
        let mut marked = BTreeSet::new();
        // What the marked values give where it isn't what is in the document.
        let mut wrong = changes.clone();
        loop {
            let left = || wrong.keys().filter(|id| !marked.contains(*id));
            let write = |fallen| -> BTreeMap<_, _> {
                let values = left().map(|id| (id.clone(), self.rewritten(id, mark, fallen)));
                let values = values.filter_map(|(id, marked)| Some((id, marked?)));
                values.collect()
            };
            let mut values = write(false);
            if values.is_empty() {
                // Records that need each other all seem to fall with another.
                values = write(true);
            }
            if values.is_empty() {
                debug_assert!(wrong.is_empty(), "{wrong:?}");
                return marked;
            }
            marked.extend(values.keys().cloned());
            wrong.extend(self.put(values, &wrong));
            wrong.retain(|id, given| self.records.get(id) != given.as_ref());
        }
    }

    /// The mark of a new change.
    pub(super) fn next_mark(&mut self, now: i64) -> Mark {
        let time = now.max(self.latest + 1);
        self.latest = time;
        let computer = self.computer.clone();
        self.seen.insert(computer.clone(), time);
        Mark { time, computer }
    }

    /// The marked values of a record as it is now in the document. For one deleted with something
    /// it needs there are none, unless `fallen`: it isn't recorded, so it comes back with that.
    fn rewritten(&self, id: &Id, mark: &Mark, fallen: bool) -> Option<Marked> {
        let known = self.marked.get(id);
        let Some(record) = self.records.get(id) else {
            let mut marked = known?.clone();
            if !fallen
                && !self
                    .required(&marked)
                    .all(|id| self.records.contains_key(id))
            {
                return None;
            }
            join_seen(&mut marked.deleted, self.seen.clone());
            return Some(marked);
        };
        let type_name = &record.type_name;
        let mut marked = known.map_or_else(|| Marked::new(type_name.clone()), Marked::clone);
        // Both ends together, or a merge could join a concept to itself.
        let is_end =
            |name: &str| **type_name == *"relation" && ["source", "target"].contains(&name);
        let differs = |name: &str| marked.value(name) != record.fields.get(name);
        let moved = differs("source") || differs("target");
        let mut written = unseen(&marked.changed, &marked.deleted).next().is_none();
        for name in self.types[type_name].fields.keys() {
            let value = record.fields.get(name);
            if is_note(type_name, name) {
                written |= marked
                    .note
                    .write(record.fields.get(name), &record.originals, mark);
                continue;
            }
            // Empty only because what it points to isn't there: it comes back with that.
            let hidden = value.is_none()
                && matches!(marked.value(name), Some(Value::Ref(id)) if !self.records.contains_key(id));
            if marked.value(name) != value && !hidden || moved && is_end(name) {
                let field = (value.cloned(), mark.clone());
                marked.fields.insert(name.clone(), field);
                written = true;
            }
        }
        // What only lost a reference with a deletion wasn't changed.
        written.then(|| {
            marked.changed.insert(mark.computer.clone(), mark.time);
            marked
        })
    }

    /// Replaces these marked values, and says what they now give for the records that can be
    /// different, so it costs in proportion to the change. `before` is what they gave where it isn't
    /// what is in the document.
    fn put(&mut self, values: BTreeMap<Id, Marked>, before: &Changes) -> Changes {
        let ids: Vec<Id> = values.keys().cloned().collect();
        let opens = self.marked.is_empty();
        // Also what was near before: it can depend on what is no longer there.
        let mut near = self.near(&ids);
        for (id, marked) in values {
            for target in references(&marked) {
                let ids = self.pointers.entry(target.clone()).or_default();
                ids.insert(id.clone());
            }
            if let Some(old) = self.marked.insert(id.clone(), marked) {
                let after = &self.marked[&id];
                for target in references(&old) {
                    if !references(after).any(|id| id == target) {
                        super::unlink(&mut self.pointers, target, &id);
                    }
                }
            }
        }
        if opens {
            // There is nothing else, so nothing to look for.
            return self.calculate(ids.into_iter().collect(), before);
        }
        near.extend(self.near(&ids));

        // Whether each can appear or disappear, and so what depends on it.
        let mut reached = BTreeMap::new();
        let (mut known, mut dead) = (BTreeSet::new(), BTreeSet::new());
        let mut todo: Vec<(Id, bool)> = Vec::new();
        todo.extend(near.into_iter().map(|id| {
            let moves = !self.settled(&id, before, &mut dead);
            (id, moves)
        }));
        while let Some((id, moves)) = todo.pop() {
            if reached.get(&id).is_some_and(|known| *known >= moves) {
                continue;
            }
            if moves {
                let pointers = self.pointers.get(&id).into_iter().flatten();
                todo.extend(pointers.map(|pointer| (pointer.clone(), self.needs(pointer, &id))));
            }
            // Of identical relations another one can be the first.
            let twins = self.twins(&id, &mut known).into_iter();
            todo.extend(twins.map(|twin| (twin, true)));
            reached.insert(id, moves);
        }
        self.calculate(reached.into_keys().collect(), before)
    }

    /// These records, what they need, and the relations between the same concepts.
    fn near(&self, ids: &[Id]) -> BTreeSet<Id> {
        let mut near = self.above(ids.to_vec());
        let mut known = BTreeSet::new();
        near.extend(ids.iter().flat_map(|id| self.twins(id, &mut known)));
        near
    }

    /// These records and all that they need, directly or not.
    fn above(&self, mut todo: Vec<Id>) -> BTreeSet<Id> {
        let mut above = BTreeSet::new();
        while let Some(id) = todo.pop() {
            if let Some(marked) = self.marked.get(&id)
                && above.insert(id)
            {
                todo.extend(self.required(marked).cloned());
            }
        }
        above
    }

    fn was_there(&self, id: &Id, before: &Changes) -> bool {
        let before = before.get(id).map(Option::is_some);
        before.unwrap_or_else(|| self.records.contains_key(id))
    }

    /// Whether by itself it stays as it was, there or not.
    fn settled<'a>(&'a self, id: &Id, before: &Changes, dead: &mut BTreeSet<&'a Id>) -> bool {
        let kept = self.kept_by(id, dead).is_some();
        if !self.was_there(id, before) {
            return !kept;
        }
        let marked = &self.marked[id];
        kept && self.required(marked).all(|id| self.was_there(id, before))
    }

    /// The document that follows from the marked values, for these records. The others must not
    /// depend on them.
    fn calculate(&self, ids: BTreeSet<Id>, before: &Changes) -> Changes {
        let mut dead = BTreeSet::new();
        let there = ids
            .iter()
            .filter(|id| self.kept_by(id, &mut dead).is_some() && self.complete(&self.marked[*id]));
        let mut there: BTreeSet<Id> = there.cloned().collect();
        let is_there = |there: &BTreeSet<Id>, id: &Id| {
            there.contains(id) || !ids.contains(id) && self.was_there(id, before)
        };
        let lost = there.iter().filter(|id| {
            let mut needed = self.required(&self.marked[*id]);
            !needed.all(|id| is_there(&there, id))
        });
        let lost = lost.cloned().collect();
        self.take_away(lost, &mut there);

        // Of identical relations only the one with the lowest id.
        let mut known = BTreeSet::new();
        let twins = there.iter().filter(|id| {
            let marked = &self.marked[*id];
            let kind = reference(marked, "type").filter(|id| is_there(&there, id));
            let ends = (
                reference(marked, "source"),
                reference(marked, "target"),
                kind,
            );
            is_relation(marked) && !known.insert(ends)
        });
        let twins = twins.cloned().collect();
        self.take_away(twins, &mut there);

        let record = |id: &Id| {
            let marked = &self.marked[id];
            let declared = &self.types[&marked.type_name];
            let values = marked.fields.iter();
            let values = values.filter_map(|(name, (value, _))| match value.as_ref()? {
                Value::Ref(id) if !is_there(&there, id) => None,
                value => Some((name.clone(), value.clone())),
            });
            let mut fields: Fields = values.collect();
            let (note, originals) = marked.note.shown();
            fields.extend(note.map(|note| ("note".into(), Value::Text(note))));
            Arc::new(Record {
                id: id.clone(),
                type_name: marked.type_name.clone(),
                version: declared.version,
                fields,
                originals,
            })
        };
        let records = ids
            .iter()
            .map(|id| (id.clone(), there.contains(id).then(|| record(id))));
        records.collect()
    }

    /// Takes these away, with what needs them.
    fn take_away(&self, mut lost: Vec<Id>, there: &mut BTreeSet<Id>) {
        while let Some(id) = lost.pop() {
            if there.remove(&id) {
                let pointers = self.pointers.get(&id).into_iter().flatten();
                lost.extend(pointers.filter(|pointer| self.needs(pointer, &id)).cloned());
            }
        }
    }

    /// The computer with the last change that keeps a record, or `None` if whoever deleted it had
    /// seen them all. One to something that hangs from it counts too, unless that was deleted by
    /// itself. Another computer comes before this one, which knows what it did, even if whoever
    /// deleted it had seen its change: that can be what made something hang from it.
    ///
    /// `dead` are those already found to keep nothing, with all that hangs from them: without it a
    /// long chain would be followed again from each of its records.
    fn kept_by<'a>(&'a self, id: &Id, dead: &mut BTreeSet<&'a Id>) -> Option<&'a Computer> {
        let (id, marked) = self.marked.get_key_value(id)?;
        let mut changes: Vec<_> = unseen(&marked.changed, &marked.deleted).collect();
        let mut known = Vec::new();
        if changes.is_empty() && !dead.contains(id) {
            let mut below = BTreeSet::from([id]);
            let mut todo = Vec::from([id]);
            while let Some(target) = todo.pop() {
                for pointer in self.pointers.get(target).into_iter().flatten() {
                    if !dead.contains(pointer)
                        && self.needs(pointer, target)
                        && below.insert(pointer)
                    {
                        todo.push(pointer);
                        let hanging = &self.marked[pointer];
                        if unseen(&hanging.changed, &hanging.deleted).next().is_some() {
                            changes.extend(unseen(&hanging.changed, &marked.deleted));
                            known.extend(unseen(&hanging.changed, &Seen::new()));
                        }
                    }
                }
            }
            if known.is_empty() {
                dead.extend(below);
            }
        }
        let own = |computer: &Computer| *computer == self.computer;
        let last = changes.into_iter();
        let (_, last) = last.max_by_key(|&(time, computer)| (!own(computer), time, computer))?;
        let others = known.into_iter().filter(|it| own(last) && !own(it.1));
        Some(others.max().map_or(last, |(_, computer)| computer))
    }

    /// All the relations between the same concepts as this one, in the same direction, also with
    /// another type. Empty if there is no other, or if their ends are `known`.
    fn twins<'a>(&'a self, id: &Id, known: &mut BTreeSet<[&'a Id; 2]>) -> Vec<Id> {
        let ends = |marked: &'a Marked| {
            let ends = [reference(marked, "source")?, reference(marked, "target")?];
            is_relation(marked).then_some(ends)
        };
        let Some(wanted) = self.marked.get(id).and_then(ends) else {
            return Vec::new();
        };
        if !known.insert(wanted) {
            return Vec::new();
        }
        // Either end leads to them all: from a concept with many relations it would take longer.
        let pointers = wanted.map(|end| &self.pointers[end]);
        let pointers = pointers.into_iter().min_by_key(|it| it.len());
        let same = pointers.into_iter().flatten();
        let same = same.filter(|id| ends(&self.marked[*id]) == Some(wanted));
        let twins: Vec<Id> = same.cloned().collect();
        if twins.len() > 1 { twins } else { Vec::new() }
    }

    /// Whether it has a value for each required field.
    fn complete(&self, marked: &Marked) -> bool {
        let mut fields = self.types[&marked.type_name].fields.iter();
        fields.all(|(name, field)| !field.required || marked.value(name).is_some())
    }

    /// What a record needs to be there.
    fn required<'a>(&'a self, marked: &'a Marked) -> impl Iterator<Item = &'a Id> {
        let fields = self.types[&marked.type_name].fields.iter();
        fields
            .filter(|(_, field)| field.required && matches!(field.kind, FieldKind::Ref(_)))
            .filter_map(|(name, _)| reference(marked, name))
    }

    fn needs(&self, id: &Id, target: &Id) -> bool {
        self.required(&self.marked[id]).any(|id| id == target)
    }
}

fn is_relation(marked: &Marked) -> bool {
    *marked.type_name == *"relation"
}

fn reference<'a>(marked: &'a Marked, field: &str) -> Option<&'a Id> {
    match marked.value(field)? {
        Value::Ref(id) => Some(id),
        _ => None,
    }
}

fn references(marked: &Marked) -> impl Iterator<Item = &Id> {
    marked.fields.values().filter_map(|(value, _)| match value {
        Some(Value::Ref(id)) => Some(id),
        _ => None,
    })
}
