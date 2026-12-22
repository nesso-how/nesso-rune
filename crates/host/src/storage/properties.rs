//! Random changes, undo, and redo come back the same from the disk.

use super::{tests::*, *};
use nesso_core::{Id, Operation, Value};
use proptest::{collection::vec, option, prelude::*, sample::select};

#[derive(Clone, Debug)]
enum Action {
    Apply(Vec<Operation>),
    /// Several batches as one step, and whether it fails at the end.
    Transaction(Vec<Vec<Operation>>, bool),
    Undo,
    Redo,
    /// With this version, which only works while there are no nodes.
    Declare(u32),
}

/// Puts a concept in project f.
fn member(concept: char) -> Operation {
    let ends = [("project", id('f')), ("concept", id(concept))];
    let id = format!("membership:{}:{}", id('f'), id(concept)).into();
    let ends = ends.map(|(name, id)| (name, Value::Ref(id)));
    create("membership", id, fields(ends))
}

fn action() -> impl Strategy<Value = Action> {
    let letters = || select("abcde".chars().collect::<Vec<_>>());
    let number = prop::num::f64::NORMAL | prop::num::f64::SUBNORMAL | prop::num::f64::ZERO;
    let node = (
        number,
        option::of(any::<bool>()),
        option::of(-NOW..NOW),
        option::of(".*"),
    );
    let operation = prop_oneof![
        (letters(), ".*").prop_map(|(at, name)| concept(id(at), &name)),
        (letters(), ".*").prop_map(|(at, name)| rename(id(at), &name)),
        letters().prop_map(|at| Operation::Delete { id: id(at) }),
        (letters(), letters(), letters()).prop_map(|(at, source, target)| {
            let ends = [("source", source), ("target", target)];
            create(
                "relation",
                id(at),
                fields(ends.map(|(name, at)| (name, Value::Ref(id(at))))),
            )
        }),
        (letters(), node).prop_map(|(concept, (x, bold, at, color))| {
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
        letters().prop_map(member),
    ];
    prop_oneof![
        8 => vec(operation.clone(), 1..3).prop_map(Action::Apply),
        3 => (vec(vec(operation, 1..3), 1..4), any::<bool>())
            .prop_map(|(batches, fails)| Action::Transaction(batches, fails)),
        3 => Just(Action::Undo),
        2 => Just(Action::Redo),
        1 => (1..3_u32).prop_map(Action::Declare),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn any_sequence_is_the_same_when_reopened(actions in vec(action(), 1..80)) {
        let folder = Folder::new();
        let mut storage = folder.open().unwrap();
        storage.declare("test.node".into(), node_type()).unwrap();
        let mut start = vec![create("project", id('f'), fields([("name", text(""))]))];
        for at in "abcde".chars() {
            start.extend([concept(id(at), ""), member(at)]);
        }
        apply(&mut storage, start).unwrap();
        for action in actions {
            // Some are refused, and then nothing is written.
            match action {
                Action::Apply(operations) => drop(apply(&mut storage, operations)),
                Action::Transaction(batches, fails) => {
                    let change = |mut transaction: Transaction| {
                        for operations in batches {
                            drop(transaction.apply(operations, &Permissions::All));
                        }
                        (transaction, if fails { Err(()) } else { Ok(()) })
                    };
                    storage.change(Author::Person, "test".into(), change).ok();
                }
                Action::Undo => storage.undo(),
                Action::Redo => storage.redo(),
                Action::Declare(version) => {
                    let declared = RecordType { version, ..node_type() };
                    drop(storage.declare("test.node".into(), declared));
                }
            }
        }
        let before = content(storage.document());
        storage.close_well();
        let reopened = folder.open().unwrap();
        prop_assert_eq!(content(reopened.document()), before);
    }
}
