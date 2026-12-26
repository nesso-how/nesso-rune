//! What two computers do comes back the same from the disk, and so does a backup.

use super::{tests::*, *};
use crate::commands::create;
use nesso_core::{Fields, Id, Marked, Operation, Permissions, Record, Seen, Value};
use proptest::{collection::vec, option, prelude::*, sample::select};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
enum Action {
    /// Batches as one step, and whether it fails at the end.
    Transaction(Vec<Vec<Operation>>, bool),
    Undo,
    Redo,
    /// With this version, and whether the nodes are made again under it, as a new version of a
    /// plugin does. Otherwise it only works while there are none.
    Declare(u32, bool),
    /// A batch on the other computer.
    Elsewhere(Vec<Operation>),
    /// Each takes all that the other has.
    Exchange,
    Reopen,
    Copy,
    /// To the last copy, and whether to undo it.
    GoBack(bool),
}

type Whole = (Contents, Seen, BTreeMap<Id, Marked>);
type Contents = (Vec<Arc<Record>>, Option<RecordType>);

fn nodes(document: &Document) -> Vec<Arc<Record>> {
    document.list("test.node", &Fields::new()).unwrap()
}

fn whole(document: &Document) -> Whole {
    let (seen, marked) = (document.seen().clone(), document.marked().clone());
    (content(document), seen, marked)
}

/// With this one, the way a document from another computer will arrive.
fn take(storage: &mut Storage, from: &Document) {
    let marked = from.marked().clone();
    let document = storage.document_mut();
    let merged = document.merge(Some(NOW), from.seen(), marked).unwrap();
    storage.write(merged.ids);
}

/// Without who wrote what of a note, which no change can bring back.
fn shown((mut records, types): Contents) -> Contents {
    for record in &mut records {
        Arc::make_mut(record).originals.clear();
    }
    (records, types)
}

/// Puts a concept in project f.
fn member(concept: char) -> Operation {
    let ends = [("project", id('f')), ("concept", id(concept))];
    let id = format!("membership:{}:{}", id('f'), id(concept)).into();
    let ends = ends.map(|(name, id)| (name, Value::Ref(id)));
    create("membership", id, fields(ends))
}

pub(super) fn operation() -> impl Strategy<Value = Operation> {
    let letters = || select("abcde".chars().collect::<Vec<_>>());
    let relations = || select("123".chars().collect::<Vec<_>>());
    let number = prop::num::f64::NORMAL | prop::num::f64::SUBNORMAL | prop::num::f64::ZERO;
    let node = (
        number,
        option::of(any::<bool>()),
        option::of(-NOW..NOW),
        option::of(".*"),
    );
    let note = option::of(select(vec!["One", "Two", "One\nTwo", "Two\nThree"]));
    prop_oneof![
        1 => (letters(), ".*").prop_map(|(at, name)| concept(id(at), &name)),
        2 => (letters(), note).prop_map(|(at, note)| {
            let fields = [("note".into(), note.map(text))].into();
            Operation::Update { id: id(at), fields }
        }),
        1 => letters().prop_map(|at| Operation::Accept { id: id(at) }),
        1 => (letters(), ".*").prop_map(|(at, name)| rename(id(at), &name)),
        1 => letters().prop_map(|at| Operation::Delete { id: id(at) }),
        1 => relations().prop_map(|at| Operation::Delete { id: id(at) }),
        1 => (relations(), letters(), letters()).prop_map(|(at, source, target)| {
            let ends = [("source", source), ("target", target)];
            create(
                "relation",
                id(at),
                fields(ends.map(|(name, at)| (name, Value::Ref(id(at))))),
            )
        }),
        1 => (letters(), node).prop_map(|(concept, (x, bold, at, color))| {
            let membership: Id = format!("membership:{}:{}", id('f'), id(concept)).into();
            let mut of_node = fields([
                ("membership", Value::Ref(membership.clone())),
                ("about", Value::Ref(id(concept))),
                ("x", Value::Number(x)),
            ]);
            of_node.extend(bold.map(|bold| ("bold".into(), Value::Bool(bold))));
            of_node.extend(at.map(|at| ("at".into(), Value::Date(at))));
            of_node.extend(color.map(|color| ("color".into(), text(&color))));
            create(
                "test.node",
                format!("test.node:{membership}").into(),
                of_node,
            )
        }),
        1 => letters().prop_map(member),
    ]
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        11 => (vec(vec(operation(), 1..3), 1..4), prop::bool::weighted(0.2))
            .prop_map(|(batches, fails)| Action::Transaction(batches, fails)),
        3 => Just(Action::Undo),
        2 => Just(Action::Redo),
        2 => (1..3_u32, any::<bool>()).prop_map(|(version, again)| Action::Declare(version, again)),
        4 => vec(operation(), 1..3).prop_map(Action::Elsewhere),
        3 => Just(Action::Exchange),
        1 => Just(Action::Reopen),
        1 => Just(Action::Copy),
        2 => any::<bool>().prop_map(Action::GoBack),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn any_sequence_is_the_same_when_reopened(actions in vec(action(), 1..80)) {
        let (folder, copies) = (Folder::new(), Folder::new());
        let mut storage = folder.open().unwrap();
        storage.declare("test.node".into(), node_type()).unwrap();
        let mut start = vec![create("project", id('f'), fields([("name", text(""))]))];
        for at in "abcde".chars() {
            start.extend([concept(id(at), ""), member(at)]);
        }
        apply(&mut storage, start).unwrap();
        let mut other = Document::open("other".into(), [("test.node".into(), node_type())]).unwrap();
        other.merge(Some(NOW), storage.document().seen(), storage.document().marked().clone()).unwrap();
        let mut copied = None;
        for action in actions {
            // Some are refused, and then nothing is written.
            match action {
                Action::Transaction(batches, fails) => {
                    let change = |mut transaction: Transaction| {
                        for operations in batches {
                            drop(transaction.apply(operations, &Permissions::All));
                        }
                        (transaction, if fails { Err(()) } else { Ok(()) })
                    };
                    storage.change(Author::Person, "test".into(), None, change).ok();
                }
                Action::Undo => drop(storage.undo()),
                Action::Redo => drop(storage.redo()),
                Action::Declare(version, again) => {
                    let declared = RecordType { version, ..node_type() };
                    let nodes = nodes(storage.document()).into_iter().filter(|_| again);
                    let nodes: Vec<_> = nodes.collect();
                    let gone = nodes.iter().map(|node| Operation::Delete { id: node.id.clone() });
                    apply(&mut storage, gone.collect()).unwrap();
                    drop(storage.declare("test.node".into(), declared));
                    let back = nodes.iter();
                    let back = back.map(|it| create("test.node", it.id.clone(), it.fields.clone()));
                    apply(&mut storage, back.collect()).unwrap();
                }
                Action::Elsewhere(batch) => {
                    let change = |mut it: Transaction| {
                        let result = it.apply(batch, &Permissions::All);
                        (it, result)
                    };
                    other.transaction(NOW, Author::Person, "test".into(), None, change).ok();
                }
                Action::Exchange => {
                    take(&mut storage, &other);
                    let (seen, marked) = (storage.document().seen(), storage.document().marked());
                    other.merge(Some(NOW), seen, marked.clone()).unwrap();
                }
                Action::Reopen => {
                    let before = whole(storage.document());
                    storage.close_well();
                    storage = folder.open().unwrap();
                    prop_assert_eq!(whole(storage.document()), before);
                }
                Action::Copy => {
                    let path = copies.0.join("copy.db");
                    storage.save_copy(path.clone()).recv().unwrap().unwrap();
                    copied = Some((path, content(storage.document())));
                }
                Action::GoBack(undo) => {
                    let Some((path, wanted)) = &copied else { continue };
                    let before = content(storage.document());
                    let stay = storage.go_back(path).unwrap();
                    let is_node = |record: &Arc<Record>| *record.type_name == *"test.node";
                    let mut wanted = wanted.clone();
                    let changed = before.1 != wanted.1;
                    let any = before.0.iter().chain(&wanted.0).any(is_node);
                    let expected = (changed && any).then(|| "test.node".into());
                    prop_assert_eq!(stay, expected.into_iter().collect());
                    if changed {
                        // The nodes of now, but for those of what the copy doesn't have.
                        wanted.0.retain(|record| !is_node(record));
                        let nodes = before.0.iter().filter(|it| is_node(it)).filter(|node| {
                            let of = node.reference("membership").unwrap();
                            wanted.0.iter().any(|record| record.id == *of)
                        });
                        let nodes: Vec<_> = nodes.cloned().collect();
                        wanted = ([wanted.0, nodes].concat(), before.1.clone());
                    }
                    prop_assert_eq!(shown(content(storage.document())), shown(wanted));
                    if undo && content(storage.document()) != before {
                        storage.undo().unwrap();
                        prop_assert_eq!(shown(content(storage.document())), shown(before));
                    }
                }
            }
        }
        let before = whole(storage.document());
        storage.close_well();
        let reopened = folder.open().unwrap();
        prop_assert_eq!(whole(reopened.document()), before);
    }
}
