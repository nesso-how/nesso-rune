//! Several computers that change one document apart and join what they did.

use super::{
    properties::{Records, assert_valid, operation, start, types},
    tests::{apply, id, text},
    *,
};
use alloc::vec;
use core::{iter, slice};
use proptest::{collection::vec as many, prelude::*, sample::Index, test_runner::RngSeed};

/// What a computer sends: up to when each wrote what it has, and the marked values.
type Sent = (Seen, BTreeMap<Id, Marked>);

fn computer(name: &str) -> Document {
    let plugins = types().into_iter().filter(|(name, _)| name.contains('.'));
    Document::open(name.into(), plugins).unwrap()
}

/// Computers with the same document, which has something of every type.
fn computers(count: usize) -> Vec<Document> {
    let start = whole(&start());
    let names = ["one", "two", "three", "four"];
    let mut all: Vec<Document> = names[..count].iter().map(|name| computer(name)).collect();
    for document in &mut all {
        take(document, &start);
    }
    all
}

fn whole(document: &Document) -> Sent {
    (document.seen().clone(), document.marked().clone())
}

/// Checks that it changed only what it said, and that no undo step touches it.
fn take(document: &mut Document, (seen, marked): &Sent) -> Merged {
    let before = (document.records.clone(), document.marked.clone());
    let merged = document.merge(Some(0), seen, marked.clone()).unwrap();
    assert_eq!(merged.ids, changed(&before, document));
    let steps = document.undo.iter().chain(&document.redo);
    let touches = |step: &Step| merged.ids.iter().any(|id| step.changes.contains_key(id));
    assert!(!steps.clone().any(touches));
    merged
}

fn changed((records, marked): &(Records, BTreeMap<Id, Marked>), now: &Document) -> Vec<Id> {
    let same = |id: &&Id| {
        records.get(*id) == now.records.get(*id) && marked.get(*id) == now.marked.get(*id)
    };
    let ids = now.marked.keys().filter(|id| !same(id));
    ids.cloned().collect()
}

fn exchange(documents: &mut [Document]) {
    let sent: Vec<Sent> = documents.iter().map(whole).collect();
    for document in documents {
        for sent in &sent {
            take(document, sent);
        }
    }
}

/// The document that follows from the marked values, worked out by looking at every record until
/// nothing changes, without the core's own functions.
fn follows(document: &Document) -> Records {
    let marked = &document.marked;
    let types = types();
    let target = |id: &Id, field: &str| match marked[id].fields.get(field) {
        Some((Some(Value::Ref(id)), _)) => Some(id.clone()),
        _ => None,
    };
    let needs = |id: &Id| -> Vec<Id> {
        let fields = types[&marked[id].type_name].fields.iter();
        let needed = fields.filter(|(_, field)| field.required);
        needed.filter_map(|(name, _)| target(id, name)).collect()
    };
    let unseen = |changed: &Seen, seen: &Seen| {
        let mut changed = changed.iter();
        changed.any(|(computer, time)| seen.get(computer).is_none_or(|seen| seen < time))
    };
    let own = |id: &&Id| unseen(&marked[*id].changed, &marked[*id].deleted);
    let changed: BTreeSet<Id> = marked.keys().filter(own).cloned().collect();
    // All that each needs, however far.
    let mut kept = changed.clone();
    for id in &changed {
        let mut above = needs(id);
        while let Some(needed) = above.pop() {
            if let Some(known) = marked.get(&needed) {
                above.extend(needs(&needed));
                if unseen(&marked[id].changed, &known.deleted) {
                    kept.insert(needed);
                }
            }
        }
    }
    kept.retain(|id| {
        let mut fields = types[&marked[id].type_name].fields.iter();
        fields.all(|(name, field)| {
            let value = marked[id].fields.get(name);
            !field.required || value.is_some_and(|(value, _)| value.is_some())
        })
    });
    loop {
        let before = kept.clone();
        kept.retain(|id| needs(id).iter().all(|id| before.contains(id)));
        if kept == before {
            break;
        }
    }
    let ends = |id: &Id| {
        let kind = target(id, "type").filter(|id| kept.contains(id));
        [target(id, "source"), target(id, "target"), kind]
    };
    let mut relations = BTreeSet::new();
    let shown = kept
        .iter()
        .filter(|id| *marked[*id].type_name != *"relation" || relations.insert(ends(id)));
    let shown: BTreeSet<&Id> = shown.collect();
    let given = |value: &Value| !matches!(value, Value::Ref(id) if !shown.contains(id));
    let record = |id: &&Id| {
        let mut record = raw(id, &marked[*id]);
        record.fields.retain(|_, value| given(value));
        ((*id).clone(), Arc::new(record))
    };
    shown.iter().map(record).collect()
}

/// A record with all that was written of it, also what can't show.
fn raw(id: &Id, marked: &Marked) -> Record {
    let fields = marked.fields.iter();
    let fields = fields.filter_map(|(name, (value, _))| Some((name.clone(), value.clone()?)));
    let (text, originals) = marked.note.shown();
    let note = text.map(|text| ("note".into(), Value::Text(text)));
    Record {
        id: id.clone(),
        type_name: marked.type_name.clone(),
        version: types()[&marked.type_name].version,
        fields: fields.chain(note).collect(),
        originals,
    }
}

fn lines(note: Option<&str>) -> BTreeSet<&str> {
    note.unwrap_or_default()
        .split('\n')
        .filter(|line| !line.is_empty())
        .collect()
}

fn write(id: Id, note: Option<&str>) -> Operation {
    let fields = [("note".into(), note.map(text))].into();
    Operation::Update { id, fields }
}

/// Batches that often meet the same note, and never give an id to two types: two computers can't
/// both be right about that.
fn batch() -> impl Strategy<Value = Vec<Operation>> {
    let note = many(
        proptest::sample::select(vec!["One", "Two", "Three", ""]),
        0..4,
    );
    let note = note.prop_map(|lines| (!lines.is_empty()).then(|| lines.join("\n")));
    let noted = || proptest::sample::select(vec!['a', 'a', 'b', 'd']).prop_map(id);
    let nobody = |operation: &Operation| matches!(operation, Operation::Create { id: Some(given), .. } if *given == id('9'));
    let operation = prop_oneof![
        8 => operation().prop_filter("an id for any type", move |it| !nobody(it)),
        3 => (noted(), note).prop_map(|(id, note)| write(id, note.as_deref())),
        1 => noted().prop_map(|id| Operation::Accept { id }),
    ];
    many(operation, 1..4)
}

#[derive(Clone, Debug)]
enum Action {
    Change(Vec<Operation>),
    Undo,
    Redo,
    /// Sends what it wrote since the last time or, rarely, all that it has.
    Send(bool),
    /// Takes one of those it can read, also again.
    Take(Index),
    /// Takes half of one, and the whole of it only later.
    TakeHalf(Index),
}

/// Which computer does something, how long after the last thing, and what.
fn story() -> impl Strategy<Value = Vec<(Index, i64, Action)>> {
    let action = prop_oneof![
        10 => batch().prop_map(Action::Change),
        3 => Just(Action::Undo),
        1 => Just(Action::Redo),
        4 => prop::bool::weighted(0.15).prop_map(Action::Send),
        8 => any::<Index>().prop_map(Action::Take),
        2 => any::<Index>().prop_map(Action::TakeHalf),
    ];
    many((any::<Index>(), 0_i64..60, action), 1..100)
}

/// What was sent, by whom, and up to when it must have been read before; `None` if all is in it.
struct Mail(Computer, Option<i64>, Sent);

fn send(document: &Document, all: bool, folder: &mut Vec<Mail>) {
    let me = document.computer.clone();
    let own = folder.iter().filter(|mail| mail.0 == me);
    let until = |mail: &Mail| mail.2.0.get(&me).copied();
    let last = own.filter_map(until).max().unwrap_or_default();
    let (seen, marked) = whole(document);
    let mail = if all {
        Mail(me, None, (seen, marked))
    } else {
        let seen = seen
            .into_iter()
            .filter(|(computer, _)| *computer == me)
            .collect();
        let new = marked
            .into_iter()
            .filter_map(|(id, it)| Some((id, it.since(&me, last)?)));
        let new = (seen, new.collect());
        Mail(me, Some(last), new)
    };
    folder.push(mail);
}

/// Those this computer can read now: from each one in order, unless all is in it.
fn readable<'a>(document: &Document, folder: &'a [Mail]) -> Vec<&'a Mail> {
    let read = |from: &Computer| document.seen.get(from).copied().unwrap_or_default();
    let known = |mail: &&Mail| mail.1.is_none_or(|after| after <= read(&mail.0));
    folder.iter().filter(known).collect()
}

fn check(document: &Document) {
    assert_valid(document);
    assert_eq!(
        document.records,
        follows(document),
        "not what the marked values give"
    );
}

fn run(count: usize, clocks: &[i64], story: Vec<(Index, i64, Action)>, order: &[Index]) {
    let mut all = computers(count);
    let mut folder = Vec::new();
    let mut time = 1000;
    for (who, wait, action) in story {
        time += wait;
        let who = who.index(count);
        let (document, now) = (&mut all[who], time + clocks[who]);
        let before = (document.records.clone(), document.marked.clone());
        let ids = match action {
            Action::Change(batch) => {
                let made =
                    document.transaction(now, Author::Person, "test".into(), None, |mut it| {
                        let result = it.apply(batch, &Permissions::All);
                        (it, result)
                    });
                made.map(|((), ids)| ids)
            }
            Action::Undo | Action::Redo => {
                let undo = matches!(action, Action::Undo);
                let step = if undo {
                    document.next_undo()
                } else {
                    document.next_redo()
                };
                let wanted = step.map(|step| step.changes.clone()).unwrap_or_default();
                let result = if undo {
                    document.undo(now)
                } else {
                    document.redo(now)
                };
                if result.is_ok() {
                    let there =
                        |(id, record): (&Id, _)| document.records.get(id) == Option::as_ref(record);
                    assert!(wanted.iter().all(there));
                }
                result
            }
            Action::Send(all) => {
                send(document, all, &mut folder);
                continue;
            }
            Action::Take(which) => {
                let mail = readable(document, &folder);
                if !mail.is_empty() {
                    take(document, &which.get(&mail).2);
                    check(document);
                }
                continue;
            }
            Action::TakeHalf(which) => {
                let mail = readable(document, &folder);
                if !mail.is_empty() {
                    let marked = which.get(&mail).2.1.clone();
                    let half = marked.len().div_ceil(2);
                    let half = marked.into_iter().take(half).collect();
                    take(document, &(Seen::new(), half));
                    check(document);
                }
                continue;
            }
        };
        assert_eq!(ids.unwrap_or_default(), changed(&before, document));
        check(document);
    }

    // All that is known of each record, joined in any order, grouping, and number of times.
    for id in all[0].marked.keys() {
        let join = |ways: &[&Marked]| {
            let mut joined = ways[0].clone();
            ways[1..].iter().for_each(|it| joined.join((*it).clone()));
            joined
        };
        let known: Vec<&Marked> = all.iter().filter_map(|it| it.marked.get(id)).collect();
        let (first, others) = known.split_first().unwrap();
        let all = join(&known);
        let backwards: Vec<&Marked> = known.iter().rev().copied().collect();
        assert_eq!(all, join(&backwards));
        if !others.is_empty() {
            assert_eq!(all, join(&[first, &join(others)]));
        }
        assert_eq!(all, join(&[&all, first, &all]));
    }

    // Each reads all that the others sent, in its own order.
    all.iter()
        .for_each(|document| send(document, false, &mut folder));
    let mut wanted = Seen::new();
    for Mail(from, _, (seen, _)) in &folder {
        let until = seen.get(from).map(|time| (from.clone(), *time));
        marks::join_seen(&mut wanted, until);
    }
    let mut order = order.iter().cycle();
    for document in &mut all {
        while wanted
            .iter()
            .any(|(from, time)| document.seen.get(from) < Some(time))
        {
            let mail = readable(document, &folder);
            let new = mail.into_iter().filter(|Mail(from, _, sent)| {
                sent.0
                    .get(from)
                    .is_some_and(|time| document.seen.get(from) < Some(time))
            });
            let new: Vec<&Mail> = new.collect();
            take(document, &order.next().unwrap().get(&new).2);
        }
        check(document);
    }
    // One that comes later, from one of them only.
    let mut late = computer("late");
    take(&mut late, &whole(&all[0]));
    for document in all[1..].iter().chain([&late]) {
        assert_eq!(document.records, all[0].records);
        assert_eq!(document.marked, all[0].marked);
        assert_eq!(document.seen, all[0].seen);
    }
    declared_anew(all);
}

/// A new version of a type on one of them deletes its records everywhere, also those hidden.
fn declared_anew(mut all: Vec<Document>) {
    let pins = all[0].by_type.get("test.pin").cloned().unwrap_or_default();
    let delete = pins.into_iter().map(|id| Operation::Delete { id });
    apply(&mut all[0], delete.collect()).unwrap();
    let before = (all[0].records.clone(), all[0].marked.clone());
    let mut declared = types()["test.pin"].clone();
    declared.version += 1;
    let ids = all[0].declare(0, "test.pin".into(), declared.clone());
    assert_eq!(ids.unwrap(), changed(&before, &all[0]));
    assert_eq!(all[0].records, before.0);
    check(&all[0]);

    // As another program would find what was saved, and as the others get what is new.
    let mut saved = computer("one");
    saved.declare(0, "test.pin".into(), declared).unwrap();
    let (seen, marked) = whole(&all[0]);
    saved.merge(None, &seen, marked).unwrap();
    assert_eq!(saved.records, all[0].records);
    let (me, last) = (all[0].computer.clone(), all[1].seen.get("one").copied());
    let new = all[0].marked.iter();
    let new = new.filter_map(|(id, it)| Some((id.clone(), it.since(&me, last.unwrap_or(0))?)));
    let new = (seen, new.collect());
    take(&mut all[1], &new);
    exchange(&mut all[..2]);
    assert_eq!(all[0].records, before.0);
    assert_eq!(all[1].records, before.0);
    assert_eq!(all[1].marked, all[0].marked);
}

/// Does these one by one, going on after those refused. Returns what was deleted by name, and all
/// that has to stay away by itself: also what wasn't there again when its target was made again.
fn work(document: &mut Document, changes: Vec<Operation>) -> [BTreeSet<Id>; 2] {
    let (mut deleted, mut away) = (BTreeSet::new(), BTreeSet::new());
    let mut fell = BTreeMap::new();
    for change in changes {
        let named = match &change {
            Operation::Delete { id } => Some(id.clone()),
            _ => None,
        };
        let before = document.records.clone();
        if apply(document, vec![change]).is_err() {
            continue;
        }
        if let Some(id) = named {
            let gone = before
                .into_keys()
                .filter(|id| !document.records.contains_key(id));
            fell.insert(id.clone(), gone.collect::<Vec<_>>());
            deleted.insert(id);
        }
        for id in deleted.clone() {
            if document.records.contains_key(&id) {
                deleted.remove(&id);
                away.extend(fell.remove(&id).into_iter().flatten());
            }
        }
        away.retain(|id| !document.records.contains_key(id));
    }
    away.extend(deleted.iter().cloned());
    [deleted, away]
}

/// Whether another relation says the same.
fn has_twin(records: &Records, relation: &Record) -> bool {
    let ends = |record: &Record| {
        let kind = record
            .reference("type")
            .filter(|id| records.contains_key(*id));
        [record.reference("source"), record.reference("target"), kind].map(Option::<&Id>::cloned)
    };
    let mut others = records.values().filter(|it| *it.type_name == *"relation");
    *relation.type_name == *"relation" && others.any(|it| ends(it) == ends(relation))
}

/// All that a record needs, directly or not, there or not.
fn needs(document: &Document, id: &Id) -> BTreeSet<Id> {
    let (mut needed, mut todo) = (BTreeSet::new(), vec![id.clone()]);
    while let Some(id) = todo.pop() {
        let record = raw(&id, &document.marked[&id]);
        for (name, field) in &types()[&record.type_name].fields {
            if let Some(target) = record.reference(name).filter(|_| field.required)
                && needed.insert(target.clone())
            {
                todo.push(target.clone());
            }
        }
    }
    needed
}

fn nothing_lost(before: Vec<Operation>, works: [Vec<Operation>; 2]) {
    let mut all = computers(2);
    work(&mut all[0], before);
    exchange(&mut all);
    let (start, known) = (all[0].records.clone(), all[0].marked.clone());
    let works = iter::zip(&mut all, works).map(|(it, changes)| work(it, changes));
    let works: Vec<_> = works.collect();
    let apart = [all[0].records.clone(), all[1].records.clone()];
    let sent = [whole(&all[0]), whole(&all[1])];
    let merged = [take(&mut all[0], &sent[1]), take(&mut all[1], &sent[0])];
    let end = &all[0].records;
    assert_eq!(*end, all[1].records);

    for (me, other) in [(0, 1), (1, 0)] {
        for id in apart[me].keys() {
            let of = |marked: &BTreeMap<Id, Marked>| marked.get(id).map(|marked| raw(id, marked));
            let (was, mine, theirs) = (of(&known), of(&sent[me].1).unwrap(), of(&sent[other].1));
            let value = |record: &Option<Record>, name: &Name| {
                record
                    .as_ref()
                    .and_then(|record| record.fields.get(name))
                    .cloned()
            };
            let mut touched = types()[&mine.type_name].fields.clone();
            touched.retain(|name, _| mine.fields.get(name) != value(&was, name).as_ref());
            if start.contains_key(id) && touched.is_empty() {
                continue;
            }
            let Some(found) = end.get(id) else {
                let joined = raw(id, &all[0].marked[id]);
                // Both changed what it needs, and both deleted what the later one says.
                let deleted_twice = !apart[other].contains_key(id)
                    && needs(&all[0], id).iter().any(|id| {
                        !end.contains_key(id) && works.iter().all(|it| it[0].contains(id))
                    });
                assert!(deleted_twice || has_twin(end, &joined), "{id} is lost");
                continue;
            };
            for name in touched.into_keys() {
                if *name == *"note" {
                    let start = was.as_ref().and_then(|was| was.text("note"));
                    let new = &lines(mine.text("note")) - &lines(start);
                    assert!(
                        lines(found.text("note")).is_superset(&new),
                        "{id} lost lines"
                    );
                    let differ = theirs.as_ref().is_some_and(|theirs| {
                        let texts = [start, theirs.text("note"), mine.text("note")];
                        let [start, theirs, mine] = texts.map(Option::unwrap_or_default);
                        theirs != start && theirs != mine
                    });
                    assert!(!differ || found.originals.len() > 1);
                    continue;
                }
                // What it points to can have been deleted.
                let shown = |value: Option<Value>| {
                    value.filter(|it| !matches!(it, Value::Ref(id) if !end.contains_key(id)))
                };
                // The other one can have won, also by putting back what was there. Both ends of a
                // relation are one value.
                let ends = ["source", "target"].map(Name::from);
                let one = if ends.contains(&name) {
                    &ends[..]
                } else {
                    slice::from_ref(&name)
                };
                let field = |marked: &BTreeMap<Id, Marked>, name| {
                    marked
                        .get(id)
                        .and_then(|marked| marked.fields.get(name))
                        .cloned()
                };
                let wrote = |name| field(&sent[other].1, name) != field(&known, name);
                let now = found.fields.get(&name).cloned();
                assert!(
                    now == shown(mine.fields.get(&name).cloned())
                        || one.iter().any(wrote) && now == shown(value(&theirs, &name)),
                    "{id} lost its {name}"
                );
            }
        }

        // What was deleted here and is there again, because of the other one.
        let returned: BTreeSet<Id> = merged[me].returned.iter().map(|it| it.0.clone()).collect();
        let back = works[me][0].iter().filter(|id| end.contains_key(*id));
        assert!(back.clone().all(|id| returned.contains(id)));
        assert!(
            returned
                .iter()
                .all(|id| !apart[me].contains_key(id) && end.contains_key(id))
        );
        // Nor what both knew was deleted, and someone made again: only what this one deleted itself.
        let deleted =
            |marked: &BTreeMap<Id, Marked>, id: &Id| marked.get(id).map(|it| it.deleted.clone());
        let mine =
            |id: &Id| start.contains_key(id) || deleted(&sent[me].1, id) != deleted(&known, id);
        assert!(returned.iter().all(mine));
        let by = &all[other].computer;
        assert!(merged[me].returned.iter().all(|it| it.1 == *by));
    }

    // What is there again is whole: the rest was taken away by itself, or needs something that was.
    for id in start.keys().filter(|id| !end.contains_key(*id)) {
        let now = raw(id, &all[0].marked[id]);
        let mut needed = types()[&now.type_name]
            .fields
            .clone()
            .into_iter()
            .filter(|it| it.1.required);
        let missing =
            needed.any(|(name, _)| now.reference(&name).is_some_and(|id| !end.contains_key(id)));
        let away = works.iter().any(|[_, away]| away.contains(id));
        assert!(
            away || missing || has_twin(end, &now),
            "{id} didn't come back"
        );
    }
}

fn single() -> impl Strategy<Value = Vec<Operation>> {
    many(batch(), 0..12).prop_map(|batches| batches.concat())
}

mod cases;
mod handed_over;

proptest! {
    // Always the same histories; for others, change the seed.
    #![proptest_config(ProptestConfig { cases: 256, rng_seed: RngSeed::Fixed(1), ..Default::default() })]

    #[test]
    fn computers_that_read_the_same_are_equal(
        count in 2_usize..=4,
        clocks in many(-300_i64..300, 4),
        story in story(),
        order in many(any::<Index>(), 16),
    ) {
        run(count, &clocks, story, &order);
    }

    #[test]
    fn nothing_done_apart_is_lost(before in single(), one in single(), two in single()) {
        nothing_lost(before, [one, two]);
    }
}
