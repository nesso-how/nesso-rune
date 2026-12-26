//! Rules that must hold after any sequence of changes, over a small set of ids so that operations
//! often meet the same records.

use super::{
    tests::{apply, id, member, pin, pin_type, text},
    *,
};
use proptest::{collection::vec, option, prelude::*, sample::select};

pub(super) type Records = BTreeMap<Id, Arc<Record>>;

/// Something that can be done to a document.
#[derive(Clone, Debug)]
enum Action {
    /// Batches as one step, going on after those refused, whether it is of the only visit, and
    /// whether it fails at the end.
    Transaction(Vec<Vec<Operation>>, bool, bool),
    Undo,
    Redo,
}

/// The ids of a type: every one it can have, and rarely one that never exists.
fn target(type_name: &str) -> BoxedStrategy<Id> {
    let letters: &[char] = match type_name {
        "group" => &['4'],
        "relation-type" => &['3', '5'],
        "relation" => &['1', '2', '6', '7'],
        "test.link" => &['8', '0', 'f'],
        "project" => &['d', 'e'],
        _ => &['a', 'b', 'c'],
    };
    let keyed = (select(&['d', 'e']), select(&['a', 'b', 'c']));
    let known = match type_name {
        "membership" => keyed.prop_map(|(p, c)| member(p, c)).boxed(),
        "test.pin" => keyed.prop_map(|(p, c)| pin(p, c)).boxed(),
        _ => select(letters.to_vec()).prop_map(id).boxed(),
    };
    prop_oneof![40 => known, 1 => Just(id('9'))].boxed()
}

pub(super) fn types() -> BTreeMap<Name, RecordType> {
    // Optional and required references to the same types, and to records of its own.
    let reference = |target: &str, required| Field {
        kind: FieldKind::Ref(target.into()),
        required,
    };
    let link = RecordType {
        version: 3,
        fields: BTreeMap::from([
            ("from".into(), reference("test.pin", true)),
            ("to".into(), reference("test.pin", false)),
            ("next".into(), reference("test.link", false)),
        ]),
        key: Vec::new(),
    };
    let mut types = nesso_types();
    types.insert("test.pin".into(), pin_type());
    types.insert("test.link".into(), link);
    types
}

fn empty() -> Document {
    let plugins = types().into_iter().filter(|(name, _)| name.contains('.'));
    Document::open("here".into(), plugins).unwrap()
}

/// As another program would find what was saved.
fn reopened(document: &Document) -> Document {
    let mut reopened = empty();
    let marked = document.marked.clone();
    reopened.merge(None, &document.seen, marked).unwrap();
    reopened
}

fn value(kind: &FieldKind) -> BoxedStrategy<Value> {
    let wild = prop_oneof![
        any::<f64>().prop_map(Value::Number),
        any::<i64>().prop_map(Value::Date),
        any::<bool>().prop_map(Value::Bool),
        "[a:]{0,3}".prop_map(|id| Value::Ref(id.into())),
        "\\PC{0,3}".prop_map(|value| text(&value)),
    ];
    let valid = match kind {
        FieldKind::Text => select(&["", "One", "Two"]).prop_map(text).boxed(),
        FieldKind::Number => (-2..2).prop_map(|n: i32| Value::Number(n.into())).boxed(),
        FieldKind::Bool => any::<bool>().prop_map(Value::Bool).boxed(),
        FieldKind::Date => (-2_i64..2).prop_map(Value::Date).boxed(),
        FieldKind::Ref(name) => target(name).prop_map(Value::Ref).boxed(),
    };
    prop_oneof![40 => valid, 1 => wild].boxed()
}

pub(super) fn operation() -> impl Strategy<Value = Operation> {
    let types: Vec<(Name, RecordType)> = types().into_iter().collect();
    select(types).prop_flat_map(|(type_name, declared)| {
        // Almost always a valid set of fields; each optional one half of the time.
        let fields: Vec<_> = declared
            .fields
            .iter()
            .map(|(name, field)| {
                let given = if field.required { 0.98 } else { 0.5 };
                let value = option::weighted(given, value(&field.kind));
                value.prop_map({
                    let name = name.clone();
                    move |value| (name.clone(), value)
                })
            })
            .collect();
        let changed = fields.clone();
        let named = type_name.clone();
        let own_id = option::weighted(
            if declared.key.is_empty() { 0.98 } else { 0.1 },
            target(&type_name),
        );
        let create = (own_id, fields).prop_map(move |(id, fields)| Operation::Create {
            type_name: named.clone(),
            id,
            fields: fields
                .into_iter()
                .filter_map(|(name, value)| Some((name, value?)))
                .collect(),
        });
        let update = (target(&type_name), changed, any::<prop::sample::Index>()).prop_map(
            |(id, fields, only)| Operation::Update {
                id,
                fields: [only.get(&fields).clone()].into(),
            },
        );
        let delete = target(&type_name).prop_map(|id| Operation::Delete { id });
        prop_oneof![5 => create, 5 => update, 2 => delete]
    })
}

fn actions() -> impl Strategy<Value = Vec<Action>> {
    let action = prop_oneof![
        14 => (vec(vec(operation(), 1..4), 1..4), any::<bool>(), prop::bool::weighted(0.1))
            .prop_map(|(batches, visit, fails)| Action::Transaction(batches, visit, fails)),
        2 => Just(Action::Undo),
        1 => Just(Action::Redo),
    ];
    vec(action, 1..80)
}

/// A document with something of every type, so that random operations have what to meet.
pub(super) fn start() -> Document {
    let create = |type_name: &str, id: Id, fields: &[(&str, Value)]| Operation::Create {
        type_name: type_name.into(),
        id: Some(id),
        fields: fields
            .iter()
            .map(|(name, value)| ((*name).into(), value.clone()))
            .collect(),
    };
    let to = |letter| Value::Ref(id(letter));
    let mut batch = Vec::new();
    for (type_name, letters) in [
        ("concept", "abc"),
        ("project", "de"),
        ("group", "4"),
        ("relation-type", "35"),
    ] {
        for letter in letters.chars() {
            batch.push(create(type_name, id(letter), &[("name", text(""))]));
        }
    }
    for (letter, kind) in [('1', '3'), ('2', '5')] {
        let fields = [("source", to('a')), ("target", to('b')), ("type", to(kind))];
        batch.push(create("relation", id(letter), &fields));
    }
    for (project, concept) in [('d', 'a'), ('d', 'b'), ('e', 'a')] {
        let fields = [("project", to(project)), ("concept", to(concept))];
        batch.push(create("membership", member(project, concept), &fields));
        let membership = Value::Ref(member(project, concept));
        let fields = [("membership", membership), ("x", Value::Number(0.0))];
        batch.push(create("test.pin", pin(project, concept), &fields));
    }
    let fields = [
        ("from", Value::Ref(pin('d', 'a'))),
        ("to", Value::Ref(pin('e', 'a'))),
    ];
    batch.push(create("test.link", id('8'), &fields));
    let mut document = empty();
    apply(&mut document, batch).unwrap();
    reopened(&document)
}

/// The rules of a valid document, written without the core's own checks.
pub(super) fn assert_valid(document: &Document) {
    let types = types();
    let mut relations = BTreeSet::new();
    for (id, record) in &document.records {
        assert_eq!(*id, record.id);
        let declared = &types[&record.type_name];
        assert_eq!(record.version, declared.version);
        for (name, field) in &declared.fields {
            assert!(!field.required || record.fields.contains_key(name));
            if let FieldKind::Ref(wanted) = &field.kind
                && let Some(target) = record.reference(name)
            {
                assert_eq!(document.records[target].type_name, *wanted);
            }
        }
        assert!(
            record
                .fields
                .keys()
                .all(|name| declared.fields.contains_key(name))
        );
        if &*record.type_name == "relation" {
            let ends = ["source", "target", "type"].map(|name| record.reference(name));
            assert_ne!(ends[0], ends[1]);
            assert!(relations.insert(ends), "two identical relations");
        }
    }
    let reopened = reopened(document);
    assert_eq!(reopened.records, document.records);
    assert_eq!(reopened.by_type, document.by_type);
    assert_eq!(reopened.referrers, document.referrers);
}

/// What a deletion leaves, worked out by looking at every record until nothing changes.
fn without(mut records: Records, id: &Id) -> Records {
    let types = types();
    records.remove(id);
    loop {
        let before = records.clone();
        let missing = |value: &Value| matches!(value, Value::Ref(id) if !before.contains_key(id));
        records.retain(|_, record| {
            let fields = &types[&record.type_name].fields;
            let mut values = record.fields.iter();
            !values.any(|(name, value)| missing(value) && fields[name].required)
        });
        for record in records.values_mut() {
            Arc::make_mut(record)
                .fields
                .retain(|_, value| !missing(value));
        }
        if records == before {
            return records;
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn any_sequence_keeps_the_document_valid(actions in actions()) {
        let mut document = start();
        let only = Visit::default();
        // The documents that undo and redo have to give back, and whether the step is of the visit.
        let (mut past, mut future) = (Vec::new(), Vec::new());
        for action in actions {
            let (before, marked) = (document.records.clone(), document.marked.clone());
            let revisions = document.revisions.clone();
            let changed = match action {
                Action::Transaction(batches, visit, fails) => {
                    let given = visit.then(|| only.clone());
                    let result = document.transaction(0, Author::Person, "test".into(), given, |mut transaction| {
                        for operations in batches {
                            let before = transaction.document().records.clone();
                            if transaction.apply(operations, &Permissions::All).is_err() {
                                assert_eq!(transaction.document().records, before);
                            }
                        }
                        (transaction, if fails { Err(()) } else { Ok(()) })
                    });
                    let changed = result.map_or(Vec::new(), |((), ids)| ids);
                    if fails {
                        prop_assert_eq!(&document.records, &before);
                    }
                    if document.records != before {
                        if !(visit && matches!(past.last(), Some((_, true)))) {
                            past.push((before.clone(), visit));
                        }
                        past.pop_if(|(start, _)| *start == document.records);
                        future.clear();
                    }
                    changed
                }
                Action::Undo => {
                    let changed = document.undo(0).unwrap();
                    prop_assert_eq!(!changed.is_empty(), !past.is_empty());
                    if let Some((records, visit)) = past.pop() {
                        prop_assert_eq!(&document.records, &records);
                        future.push((before.clone(), visit));
                    }
                    changed
                }
                Action::Redo => {
                    let changed = document.redo(0).unwrap();
                    prop_assert_eq!(!changed.is_empty(), !future.is_empty());
                    if let Some((records, visit)) = future.pop() {
                        prop_assert_eq!(&document.records, &records);
                        past.push((before.clone(), visit));
                    }
                    changed
                }
            };
            let differs = |id: &&Id| {
                before.get(*id) != document.records.get(*id)
                    || marked.get(*id) != document.marked.get(*id)
            };
            let expected: Vec<Id> = document.marked.keys().filter(differs).cloned().collect();
            prop_assert_eq!(changed, expected);
            prop_assert_eq!(document.undo.len(), past.len());
            prop_assert_eq!(document.redo.len(), future.len());
            assert_valid(&document);
            for name in types().keys() {
                let of_type = |records: &Records| -> BTreeMap<Id, Arc<Record>> {
                    let records = records.iter().filter(|(_, record)| record.type_name == *name);
                    records.map(|(id, record)| (id.clone(), record.clone())).collect()
                };
                let (before, after) = (of_type(&before), of_type(&document.records));
                let grew = |field: Option<&Name>| {
                    let part = (name.clone(), field.cloned());
                    document.revision(&part) > revisions.get(&part).copied().unwrap_or(0)
                };
                prop_assert_eq!(grew(None), !before.keys().eq(after.keys()), "{}", name);
                for field in types()[name].fields.keys() {
                    let changed = after.iter().any(|(id, after)| {
                        let before = before.get(id);
                        before.is_some_and(|before| before.fields.get(field) != after.fields.get(field))
                    });
                    prop_assert_eq!(grew(Some(field)), changed, "{} {}", name, field);
                }
            }
        }
    }

    #[test]
    fn a_deletion_follows_every_reference(
        batches in vec(vec(operation(), 1..3), 1..60),
        at in any::<prop::sample::Index>(),
    ) {
        let mut document = start();
        for batch in batches {
            // Some are refused, and the document stays as it was.
            drop(apply(&mut document, batch));
        }
        prop_assume!(!document.records.is_empty());
        let ids: Vec<Id> = document.records.keys().cloned().collect();
        let id = at.get(&ids);
        let expected = without(document.records.clone(), id);
        let relations: Vec<_> = expected
            .values()
            .filter(|record| &*record.type_name == "relation")
            .map(|record| ["source", "target", "type"].map(|name| record.reference(name)))
            .collect();
        let distinct: BTreeSet<_> = relations.iter().collect();
        let result = apply(&mut document, [Operation::Delete { id: id.clone() }].into());
        if distinct.len() < relations.len() {
            prop_assert_eq!(result.unwrap_err().code, ErrorCode::IdenticalRelations);
        } else {
            prop_assert_eq!(result, Ok(()));
            prop_assert_eq!(&document.records, &expected);
        }
    }
}
