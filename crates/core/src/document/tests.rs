use super::*;
use alloc::vec;

/// A UUID that starts with a hexadecimal digit and is easy to tell apart.
pub(super) fn id(digit: char) -> Id {
    format!("{digit}0000000-0000-4000-8000-000000000000").into()
}

pub(super) fn member(project: char, concept: char) -> Id {
    format!("membership:{}:{}", id(project), id(concept)).into()
}

pub(super) fn pin(project: char, concept: char) -> Id {
    format!("test.pin:{}", member(project, concept)).into()
}

pub(super) fn text(value: &str) -> Value {
    Value::Text(value.into())
}

fn to(digit: char) -> Value {
    Value::Ref(id(digit))
}

fn fields<const N: usize>(fields: [(&str, Value); N]) -> Fields {
    fields.map(|(name, value)| (name.into(), value)).into()
}

fn create<const N: usize>(
    type_name: &str,
    id: Option<Id>,
    values: [(&str, Value); N],
) -> Operation {
    Operation::Create {
        type_name: type_name.into(),
        id,
        fields: fields(values),
    }
}

fn update<const N: usize>(id: Id, values: [(&str, Option<Value>); N]) -> Operation {
    Operation::Update {
        id,
        fields: values.map(|(name, value)| (name.into(), value)).into(),
    }
}

fn delete(id: Id) -> Operation {
    Operation::Delete { id }
}

fn relation(at: char, source: char, target: char, kind: Option<char>) -> Operation {
    let mut ends = fields([("source", to(source)), ("target", to(target))]);
    ends.extend(kind.map(|kind| ("type".into(), to(kind))));
    Operation::Create {
        type_name: "relation".into(),
        id: Some(id(at)),
        fields: ends,
    }
}

pub(super) fn apply(document: &mut Document, operations: Vec<Operation>) -> Result<(), Error> {
    apply_as(&Permissions::All, document, operations)
}

fn apply_as(
    permissions: &Permissions,
    document: &mut Document,
    operations: Vec<Operation>,
) -> Result<(), Error> {
    let change = |mut transaction: Transaction| {
        let result = transaction.apply(operations, permissions);
        (transaction, result)
    };
    let result = document.transaction(0, Author::Person, "test".into(), None, change);
    result.map(drop)
}

fn refused(document: &mut Document, operations: Vec<Operation>) -> ErrorCode {
    let before = document.records.clone();
    let error = apply(document, operations).unwrap_err();
    assert_eq!(document.records, before, "{error}");
    error.code
}

/// A type any plugin could declare: a pin, one per membership, that can mention a concept.
pub(super) fn pin_type() -> RecordType {
    let field = |kind, required| Field { kind, required };
    let reference = |target: &str| FieldKind::Ref(target.into());
    RecordType {
        version: 1,
        fields: BTreeMap::from([
            ("membership".into(), field(reference("membership"), true)),
            ("about".into(), field(reference("concept"), false)),
            ("at".into(), field(FieldKind::Date, false)),
            ("x".into(), field(FieldKind::Number, true)),
        ]),
        key: vec!["membership".into()],
    }
}

/// Concepts a, b, and c; relations 1, a → b with type 3, and 2, b → c without one. Project d
/// holds every concept; project e holds a and b. Each membership has a pin about c.
fn document() -> Document {
    let mut document =
        Document::open("here".into(), [("test.pin".into(), pin_type())], []).unwrap();
    let mut batch = vec![
        create("project", Some(id('d')), [("name", text("D"))]),
        create("project", Some(id('e')), [("name", text(""))]),
        create("relation-type", Some(id('3')), [("name", text("causes"))]),
        relation('1', 'a', 'b', Some('3')),
        relation('2', 'b', 'c', None),
    ];
    // Created last: references are checked at the end of the batch.
    for concept in ['a', 'b', 'c'] {
        batch.push(create("concept", Some(id(concept)), [("name", text("C"))]));
    }
    for (project, concept) in [('d', 'a'), ('d', 'b'), ('d', 'c'), ('e', 'a'), ('e', 'b')] {
        let ends = [("project", to(project)), ("concept", to(concept))];
        batch.push(create("membership", None, ends));
        let fields = [
            ("membership", Value::Ref(member(project, concept))),
            ("about", to('c')),
            ("x", Value::Number(1.0)),
        ];
        batch.push(create("test.pin", None, fields));
    }
    apply(&mut document, batch).unwrap();
    document
}

#[test]
fn a_batch_can_delete_what_a_deletion_already_took() {
    let mut document = document();
    apply(&mut document, vec![delete(id('a')), delete(id('1'))]).unwrap();
    assert!(document.get(&id('1')).is_none());
}

#[test]
fn invalid_operations_reject_the_whole_batch() {
    use ErrorCode::*;
    let name = || [("name", text("New"))];
    let f = || Some(id('f'));
    let cases = [
        (relation('f', 'a', '9', None), MissingReference),
        // To a record of another type.
        (relation('f', 'a', 'd', None), MissingReference),
        (relation('f', 'a', 'a', None), SelfRelation),
        (update(id('1'), [("target", Some(to('a')))]), SelfRelation),
        (create("concept", f(), []), MissingField),
        (update(id('a'), [("name", None)]), MissingField),
        (
            create("concept", f(), [("name", Value::Bool(true))]),
            InvalidValue,
        ),
        (
            update(pin('d', 'a'), [("x", Some(Value::Number(f64::NAN)))]),
            InvalidValue,
        ),
        (
            update(pin('d', 'a'), [("at", Some(Value::Date(i64::MIN)))]),
            InvalidValue,
        ),
        (update(id('a'), [("label", Some(text("")))]), UnknownField),
        (update(id('a'), [("label", None)]), UnknownField),
        (create("concept", Some(id('a')), name()), AlreadyExists),
        (
            create(
                "membership",
                None,
                [("project", to('d')), ("concept", to('a'))],
            ),
            AlreadyExists,
        ),
        (create("concept", None, name()), InvalidId),
        (create("concept", Some("f".into()), name()), InvalidId),
        (create("concept", Some(id('F')), name()), InvalidId),
        // A plugin can't take the id of a record with a key.
        (create("concept", Some(member('e', 'c')), name()), InvalidId),
        (
            create(
                "membership",
                f(),
                [("project", to('e')), ("concept", to('c'))],
            ),
            InvalidId,
        ),
        (
            update(member('d', 'c'), [("project", Some(to('e')))]),
            KeyField,
        ),
        (create("unknown", f(), []), UnknownRecordType),
        (update(id('9'), []), NotFound),
        (delete(id('9')), NotFound),
    ];
    let mut document = document();
    for (operation, code) in cases {
        let case = format!("{operation:?}");
        let batch = vec![delete(id('e')), operation];
        assert_eq!(refused(&mut document, batch), code, "{case}");
    }
    assert_eq!(document.undo.len(), 1);
}

#[test]
fn identical_relations_are_refused() {
    let mut document = document();
    let twin = |kind| vec![relation('5', 'a', 'b', kind)];
    assert_eq!(
        refused(&mut document, twin(Some('3'))),
        ErrorCode::IdenticalRelations
    );
    apply(&mut document, twin(None)).expect("without a type it is another relation");
    let typed = update(id('5'), [("type", Some(to('3')))]);
    assert_eq!(
        refused(&mut document, vec![typed]),
        ErrorCode::IdenticalRelations
    );

    // Without their type, the two relations a → b would be the same.
    let error = apply(&mut document, vec![delete(id('3'))]).unwrap_err();
    assert_eq!(error.code, ErrorCode::IdenticalRelations);
    for relation in ['1', '5'] {
        assert!(error.message.contains(&*id(relation)), "{error}");
    }
    apply(&mut document, vec![delete(id('3')), delete(id('5'))]).unwrap();
    apply(&mut document, vec![relation('6', 'c', 'b', None)]).expect("another source");
    apply(&mut document, vec![relation('5', 'b', 'a', None)]).expect("the opposite direction");
}

#[test]
fn a_transaction_is_one_step_or_nothing() {
    let mut document = document();
    let before = document.records.clone();
    // Leaves something to redo.
    apply(&mut document, vec![delete(id('e'))]).unwrap();
    document.undo(0).unwrap();
    let part = ("concept".into(), Some("name".into()));
    let revision = document.revision(&part);
    let rename = |name| vec![update(id('a'), [("name", Some(text(name)))])];
    let mut run = |change: &dyn Fn(&mut Transaction) -> Result<(), Error>| {
        let author = Author::Plugin("maps".into());
        let result =
            document.transaction(0, author, "maps.clear".into(), None, |mut transaction| {
                let result = change(&mut transaction);
                (transaction, result)
            });
        let ids = result.map(|((), ids)| ids);
        let revision = document.revision(&part);
        (ids, document.records.clone(), revision, document.redo.len())
    };

    // Refused, after a change that was fine and one that was refused.
    let result = run(&|transaction| {
        transaction.apply(rename("New"), &Permissions::All)?;
        let missing = transaction.apply(vec![delete(id('9'))], &Permissions::All);
        assert_eq!(missing.unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(
            transaction.document().get(&id('a')).unwrap().fields["name"],
            text("New")
        );
        transaction.apply(vec![delete(id('a'))], &Permissions::All)?;
        transaction.apply(vec![delete(id('a'))], &Permissions::All)
    });
    assert_eq!(result.0.unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(
        (result.1, result.2, result.3),
        (before.clone(), revision, 1)
    );

    // It ends as it started, so there is nothing to undo.
    let result = run(&|transaction| {
        transaction.apply(rename("New"), &Permissions::All)?;
        transaction.apply(rename("C"), &Permissions::All)
    });
    assert_eq!(result, (Ok(vec![]), before.clone(), revision, 1));

    // A caller can go on after an error.
    let result = run(&|transaction| {
        transaction.apply(rename("New"), &Permissions::All)?;
        drop(transaction.apply(vec![delete(id('9'))], &Permissions::All));
        transaction.apply(rename("Newer"), &Permissions::All)
    });
    assert_eq!(result.0, Ok(vec![id('a')]));
    assert_eq!(result.3, 0);
    for travel in [Document::undo, Document::redo, Document::undo] {
        assert_eq!(travel(&mut document, 0), Ok(vec![id('a')]));
        let step = document.next_undo().filter(|it| &*it.command != "test");
        let step = step.or(document.next_redo()).unwrap();
        assert_eq!(step.author, Author::Plugin("maps".into()));
        assert_eq!(&*step.command, "maps.clear");
    }
    assert_eq!(document.records, before);
}

#[test]
fn a_visit_is_one_step_until_something_else_changes() {
    let mut document = document();
    let start = document.records.clone();
    let visit = Visit::default();
    let write = |document: &mut Document, visit: &Visit, author, command: &str, note: &str| {
        let operations = vec![update(id('a'), [("note", Some(text(note)))])];
        let change = |mut transaction: Transaction| {
            let result = transaction.apply(operations, &Permissions::All);
            (transaction, result)
        };
        let result = document.transaction(0, author, command.into(), Some(visit.clone()), change);
        (result.unwrap().1, document.undo.len())
    };
    let person = || Author::Person;
    let changed = || vec![id('a')];
    assert_eq!(
        write(&mut document, &visit, person(), "write", "O"),
        (changed(), 2)
    );
    assert_eq!(
        write(&mut document, &visit, person(), "write", "On"),
        (changed(), 2)
    );

    // Undone and redone whole, and then it goes on.
    let written = document.records.clone();
    document.undo(0).unwrap();
    assert_eq!(document.records, start);
    document.redo(0).unwrap();
    assert_eq!(document.records, written);
    assert_eq!(
        write(&mut document, &visit, person(), "write", "One"),
        (changed(), 2)
    );

    // Nothing else is ever taken into it.
    let agent = Author::Agent("helper".into());
    assert_eq!(
        write(&mut document, &visit, agent, "write", "Two"),
        (changed(), 3)
    );
    assert_eq!(
        write(&mut document, &visit, person(), "write", "Three"),
        (changed(), 4)
    );
    assert_eq!(
        write(&mut document, &visit, person(), "other", "Four"),
        (changed(), 5)
    );
    assert_eq!(
        write(&mut document, &Visit::default(), person(), "other", "Five"),
        (changed(), 6)
    );
    apply(&mut document, vec![delete(id('e'))]).unwrap();
    assert_eq!(
        write(&mut document, &visit, person(), "write", "Six"),
        (changed(), 8)
    );

    // Back to how it was, it leaves no step, but the change is still one to save.
    assert_eq!(
        write(&mut document, &visit, person(), "write", "Five"),
        (changed(), 7)
    );
    for _ in 0..6 {
        document.undo(0).unwrap();
    }
    assert_eq!(document.records, start);
}

#[test]
fn an_equal_number_leaves_the_record_as_it_was() {
    let mut document = document();
    let x = |value| vec![update(pin('d', 'a'), [("x", Some(Value::Number(value)))])];
    apply(&mut document, x(0.0)).unwrap();
    apply(&mut document, x(-0.0)).unwrap();
    assert_eq!(document.undo.len(), 2, "the start, and x = 0");
    let Some(Value::Number(x)) = document.get(&pin('d', 'a')).unwrap().fields.get("x") else {
        panic!("no x");
    };
    assert!(x.is_sign_positive());
}

#[test]
fn permissions_cover_what_operations_name() {
    let mut document = document();
    let permissions = Permissions::Only {
        read: ["project".into()].into(),
        write: ["concept".into()].into(),
    };
    assert!(permissions.check_read("project").is_ok());
    assert!(permissions.check_read("concept").is_ok());
    assert!(permissions.check_read("relation").is_err());
    let mut run = |operation| {
        let result = apply_as(&permissions, &mut document, vec![operation]);
        result.map_err(|error| error.code)
    };
    for operation in [
        create("group", Some(id('f')), [("name", text(""))]),
        update(id('d'), [("name", Some(text("")))]),
        delete(id('1')),
    ] {
        assert_eq!(run(operation), Err(ErrorCode::PermissionDenied));
    }
    // It takes relations, memberships, and pins with it.
    assert_eq!(run(delete(id('a'))), Ok(()));

    assert!(Permissions::Read.check_read("anything").is_ok());
    let result = apply_as(&Permissions::Read, &mut document, vec![delete(id('d'))]);
    assert_eq!(result.unwrap_err().code, ErrorCode::PermissionDenied);
}

#[test]
fn list_filters_by_field() {
    let document = document();
    let ids = |type_name, filter| {
        let found = document.list(type_name, &filter).unwrap();
        found.iter().map(|record| record.id.clone()).collect()
    };
    let members: Vec<Id> = ids("membership", fields([("concept", to('a'))]));
    assert_eq!(members, [member('d', 'a'), member('e', 'a')]);
    let named: Vec<Id> = ids("project", fields([("name", text("D"))]));
    assert_eq!(named, [id('d')]);
    let unknown = document.list("concept", &fields([("label", text(""))]));
    assert_eq!(unknown.unwrap_err().code, ErrorCode::UnknownField);
}

#[test]
fn declarations_are_checked() {
    let mut document = document();
    let mut declare = |name: &str, declared| {
        let result = document.declare(0, name.into(), declared);
        result.map(drop).map_err(|error| error.code)
    };
    for name in [
        "concept", "pin", ".pin", "test.", "test.a.b", "Test.pin", "test.a:b",
    ] {
        let result = declare(name, pin_type());
        assert_eq!(result, Err(ErrorCode::InvalidRecordType), "{name}");
    }
    for key in ["about", "x", "missing"] {
        let key = vec![key.into()];
        let declared = RecordType { key, ..pin_type() };
        let result = declare("test.other", declared);
        assert_eq!(result, Err(ErrorCode::InvalidRecordType));
    }
    assert_eq!(declare("test.pin", pin_type()), Ok(()), "the same again");
    let version = RecordType {
        version: 2,
        ..pin_type()
    };
    assert_eq!(
        declare("test.pin", version),
        Err(ErrorCode::RecordTypeInUse)
    );
}

#[test]
fn undo_never_brings_back_records_of_a_replaced_declaration() {
    let mut wider = pin_type();
    wider.fields.insert(
        "y".into(),
        Field {
            kind: FieldKind::Number,
            required: true,
        },
    );
    let rename = |name| vec![update(id('d'), [("name", Some(text(name)))])];

    let mut document = document();
    let pins = document.list("test.pin", &Fields::new()).unwrap();
    let pins = pins.iter().map(|pin| delete(pin.id.clone())).collect();
    apply(&mut document, pins).unwrap();
    apply(&mut document, rename("Later")).unwrap();
    document
        .declare(0, "test.pin".into(), wider.clone())
        .unwrap();
    assert_eq!(document.undo.len(), 1, "the later step has no pins");

    let mut document = self::document();
    document.undo(0).unwrap();
    document.declare(0, "test.pin".into(), wider).unwrap();
    assert!(document.next_redo().is_none());
}

#[test]
fn a_document_opens_only_with_valid_records() {
    let document = document();
    let records = || {
        document
            .records
            .values()
            .map(|record| Record::clone(record))
    };
    let open = |records: Vec<Record>| {
        Document::open("here".into(), [("test.pin".into(), pin_type())], records)
    };
    let opened = open(records().collect()).unwrap();
    assert_eq!(opened.records, document.records);
    assert!(opened.undo.is_empty());

    let broken = |at: Id, change: fn(&mut Record)| {
        let mut records: Vec<Record> = records().collect();
        change(records.iter_mut().find(|record| record.id == at).unwrap());
        open(records).unwrap_err()
    };
    type Change = fn(&mut Record);
    let cases: [(Id, Change, ErrorCode); 4] = [
        (id('a'), |r| r.version = 2, ErrorCode::WrongVersion),
        (id('a'), |r| r.id = id('f'), ErrorCode::MissingReference),
        (id('a'), |r| r.id = id('b'), ErrorCode::AlreadyExists),
        (member('d', 'a'), |r| r.id = id('f'), ErrorCode::InvalidId),
    ];
    for (at, change, code) in cases {
        assert_eq!(broken(at, change).code, code);
    }
    let error = broken(id('a'), |record| record.fields.clear());
    assert_eq!(error.code, ErrorCode::MissingField);
    assert!(error.message.contains(&*id('a')), "{error}");
    // The declaration of its plugin is missing.
    let error = Document::open("here".into(), [], records()).unwrap_err();
    assert_eq!(error.code, ErrorCode::UnknownRecordType);
}
