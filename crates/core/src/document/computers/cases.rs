//! Cases that random histories meet too rarely, or don't explain.

use super::{
    super::tests::{member, pin},
    *,
};
use alloc::string::String;

/// Computers and all that each sent after each change, to try it in every order.
struct Trial(Vec<Document>, Vec<Sent>);

impl Trial {
    fn new() -> Self {
        Self(computers(3), Vec::new())
    }

    fn change(&mut self, who: usize, operation: Operation) {
        apply(&mut self.0[who], vec![operation]).unwrap();
        self.1.push(whole(&self.0[who]));
    }

    fn take(&mut self, who: usize, from: usize) {
        let sent = whole(&self.0[from]);
        take(&mut self.0[who], &sent);
    }

    /// The text of the note of concept a once all have read all, and what each wrote.
    fn end(&mut self) -> (String, Vec<(String, String)>) {
        exchange(&mut self.0);
        let end = self.0[0].records.clone();
        assert!(self.0.iter().all(|document| document.records == end));
        let mut orders = vec![Vec::new()];
        for at in 0..self.1.len() {
            let longer = orders.into_iter().flat_map(|order: Vec<usize>| {
                (0..=order.len()).map(move |place| {
                    let mut order = order.clone();
                    order.insert(place, at);
                    order
                })
            });
            orders = longer.collect();
        }
        for order in orders {
            let mut late = computer("late");
            order
                .iter()
                .for_each(|&at| drop(take(&mut late, &self.1[at])));
            assert_eq!(late.records, end, "{order:?}");
        }
        let record = &end[&id('a')];
        let written = |text: &Option<Arc<str>>| text.as_deref().unwrap_or_default().into();
        let originals = record.originals.iter();
        let originals = originals.map(|(mark, text)| ((*mark.computer).into(), written(text)));
        let text = record.text("note").unwrap_or_default().into();
        (text, originals.collect())
    }
}

fn note(text: &str) -> Operation {
    write(id('a'), Some(text))
}

fn to(at: char) -> Value {
    Value::Ref(id(at))
}

fn set(document: &mut Document, id: Id, field: &str, value: Value) {
    let fields = [(field.into(), Some(value))].into();
    apply(document, vec![Operation::Update { id, fields }]).unwrap();
}

/// Creates a relation from concept a.
fn relate(document: &mut Document, at: char, target: char) {
    let create = Operation::Create {
        type_name: "relation".into(),
        id: Some(id(at)),
        fields: [("source".into(), to('a')), ("target".into(), to(target))].into(),
    };
    apply(document, vec![create]).unwrap();
}

fn accept() -> Operation {
    Operation::Accept { id: id('a') }
}

fn from<const N: usize>(originals: [(&str, &str); N]) -> Vec<(String, String)> {
    originals
        .map(|(computer, text)| (computer.into(), text.into()))
        .into()
}

#[test]
fn a_note_written_on_two_computers_keeps_both_until_someone_accepts_it() {
    let mut trial = Trial::new();
    trial.change(0, note("Same\nOne\nEnd"));
    trial.change(1, note("Same\nTwo\nEnd"));
    let both = from([("one", "Same\nOne\nEnd"), ("two", "Same\nTwo\nEnd")]);
    // At the same time, so the name of the computer decides.
    assert_eq!(trial.end(), ("Same\nTwo\nOne\nEnd".into(), both.clone()));

    // Not when someone goes on writing, also while someone else accepts it.
    trial.change(2, note("Same\nThree\nEnd"));
    assert_eq!(trial.end(), ("Same\nThree\nEnd".into(), both.clone()));
    trial.change(1, accept());
    trial.change(0, note("Same\nFour\nEnd"));
    assert_eq!(trial.end(), ("Same\nFour\nEnd".into(), vec![]));
}

#[test]
fn lines_that_a_note_repeats_stay_in_order() {
    let mut trial = Trial::new();
    trial.change(0, note("B\nA\nB"));
    trial.change(1, note("A\nA\nA"));
    assert_eq!(trial.end().0, "A\nA\nB\nA\nB");
}

#[test]
fn accepting_a_note_can_be_undone() {
    let mut trial = Trial::new();
    trial.change(0, note("One"));
    trial.change(1, note("Two"));
    let before = trial.end();
    trial.change(2, accept());
    let part = ("concept".into(), Some("note".into()));
    assert_eq!(trial.end(), (before.0.clone(), vec![]));
    let revision = trial.0[2].revision(&part);
    trial.0[2].undo(0).unwrap();
    assert!(trial.0[2].revision(&part) > revision);
    trial.1.push(whole(&trial.0[2]));
    assert_eq!(trial.end(), before);
    trial.0[2].redo(0).unwrap();
    trial.1.push(whole(&trial.0[2]));
    assert_eq!(trial.end(), (before.0, vec![]));
}

#[test]
fn accepting_a_note_leaves_what_it_has_not_seen() {
    let mut trial = Trial::new();
    trial.change(0, note("One"));
    trial.change(1, note("Two"));
    trial.take(0, 1);
    trial.change(0, accept());
    trial.change(2, note("Three"));
    let all = from([("one", "One"), ("three", "Three"), ("two", "Two")]);
    assert_eq!(trial.end(), ("Two\nThree\nOne".into(), all));
}

#[test]
fn accepting_a_note_twice_in_parts_is_not_accepting_it() {
    // Nobody saw the text of the first computer next to that of the second.
    let mut trial = Trial::new();
    trial.change(0, note("One"));
    trial.change(1, note("Two"));
    trial.change(2, note("Three"));
    for who in [0, 1] {
        trial.take(who, 2);
        trial.change(who, accept());
        assert!(trial.0[who].records[&id('a')].originals.is_empty());
    }
    assert_eq!(trial.end().1.len(), 3);
}

#[test]
fn a_note_that_was_replaced_never_comes_back() {
    // The last one has seen what the second wrote, but not what that had replaced.
    let mut trial = Trial::new();
    trial.change(0, note("One"));
    trial.take(1, 0);
    trial.change(1, note("Two"));
    let only = |marked: &BTreeMap<Id, Marked>| marked[&id('a')].since(&"two".into(), 0).unwrap();
    let (seen, marked) = whole(&trial.0[1]);
    let mut new = only(&marked);
    new.note.versions.retain(|computer, _| &**computer == "two");
    take(&mut trial.0[2], &(seen, [(id('a'), new)].into()));
    trial.change(2, note("Three"));
    assert_eq!(trial.end(), ("Three".into(), vec![]));
}

#[test]
fn a_computer_sends_only_what_is_its_own_and_new() {
    let mut all = computers(2);
    let fields = ["name", "note"].map(|name| (name.into(), Some(text("One"))));
    let update = Operation::Update {
        id: id('a'),
        fields: fields.into(),
    };
    apply(&mut all[0], vec![update]).unwrap();
    let sent = all[0].seen["one"];
    let since = |document: &Document, time| document.marked[&id('a')].since(&"one".into(), time);
    assert_eq!(since(&all[0], sent), None);
    exchange(&mut all);
    set(&mut all[1], id('a'), "name", text("Two"));
    exchange(&mut all);
    let new = since(&all[0], sent - 1).unwrap();
    assert!(new.fields.is_empty() && new.note != Note::default());
}

#[test]
fn a_note_keeps_only_the_latest_texts_apart() {
    let mut all = computers(2);
    for n in 0..12 {
        for (document, name) in iter::zip(&mut all, ["One", "Two"]) {
            apply(document, vec![note(&format!("{name} {n}"))]).unwrap();
        }
        exchange(&mut all);
    }
    let originals = &all[0].records[&id('a')].originals;
    let texts: Vec<_> = originals.values().flatten().map(|it| &**it).collect();
    assert_eq!(texts.len(), 10);
    assert_eq!(texts[..2], ["One 7", "Two 7"]);
    assert_eq!(all[0].records, all[1].records);
    apply(&mut all[1], vec![accept()]).unwrap();
    exchange(&mut all);
    assert!(all[0].records[&id('a')].originals.is_empty());
}

#[test]
fn accepting_all_the_texts_that_are_kept_is_enough() {
    let start = whole(&start());
    let names = (1..=13).map(|n| format!("{n:02}"));
    let mut all: Vec<Document> = names.map(|name| computer(&name)).collect();
    all.iter_mut().for_each(|it| drop(take(it, &start)));
    let (last, writers) = all.split_last_mut().unwrap();
    for document in &mut *writers {
        let text = format!("From {}", document.computer);
        apply(document, vec![note(&text)]).unwrap();
    }
    // It accepts without the oldest, which is not among those kept.
    let sent: Vec<Sent> = writers.iter().map(whole).collect();
    sent[1..].iter().for_each(|sent| drop(take(last, sent)));
    assert_eq!(last.records[&id('a')].originals.len(), 10);
    apply(last, vec![accept()]).unwrap();

    let editor = &mut writers[11];
    sent.iter().for_each(|sent| drop(take(editor, sent)));
    assert_eq!(editor.records[&id('a')].originals.len(), 10);
    take(editor, &whole(last));
    apply(editor, vec![note("Edited")]).unwrap();
    check(editor);
    assert!(editor.records[&id('a')].originals.is_empty());
    exchange(&mut all);
    assert!(all.iter().all(|it| it.records == all[0].records));
}

#[test]
fn notes_too_different_to_compare_stay_one_after_the_other() {
    // How many lines differ, and how often the one they share is there.
    for (count, times) in [(1000, 1), (1001, 2)] {
        let mut all = computers(2);
        let mut texts = ["One", "Two"].map(|name| {
            let mut lines: Vec<_> = (0..count).map(|n| format!("{name} {n}")).collect();
            lines[500] = "Shared".into();
            lines.join("\n")
        });
        for (document, text) in iter::zip(&mut all, &texts) {
            apply(document, vec![note(&format!("Start\n{text}\nEnd"))]).unwrap();
        }
        exchange(&mut all);
        let found = all[0].records[&id('a')].text("note").unwrap();
        assert_eq!(found.matches("Shared").count(), times);
        assert_eq!(all[1].records[&id('a')].text("note"), Some(found));
        if times == 2 {
            texts.reverse();
            assert_eq!(found, format!("Start\n{}\nEnd", texts.join("\n")));
        }
    }
}

#[test]
fn equal_notes_need_nobody_to_accept_them() {
    let mut trial = Trial::new();
    trial.change(0, note("Equal"));
    trial.change(1, note("Equal"));
    assert_eq!(trial.end(), ("Equal".into(), vec![]));
    trial.change(0, note(""));
    trial.change(1, write(id('a'), None));
    assert_eq!(trial.end(), (String::new(), vec![]));
}

#[test]
fn what_was_changed_elsewhere_comes_back_whole() {
    let mut all = computers(2);
    let start = all[0].records.clone();
    let delete = |id| vec![Operation::Delete { id }];
    apply(&mut all[0], delete(id('a'))).unwrap();
    apply(&mut all[0], delete(id('c'))).unwrap();
    // The pin needs a membership, which needs the concept.
    set(&mut all[1], pin('d', 'a'), "x", Value::Number(5.0));
    let sent = whole(&all[1]);
    let merged = take(&mut all[0], &sent);
    assert_eq!(merged.returned, [(id('a'), "two".into())]);
    exchange(&mut all);
    assert_eq!(all[0].records, all[1].records);
    let ids = |records: &Records| records.keys().cloned().collect::<BTreeSet<_>>();
    let mut left = ids(&start);
    left.remove(&id('c'));
    assert_eq!(ids(&all[0].records), left);
}

#[test]
fn what_comes_back_names_who_brought_it_back() {
    let mut all = computers(2);
    let deleted = ['c', '2'].map(|at| Operation::Delete { id: id(at) });
    apply(&mut all[0], deleted.into()).unwrap();
    // Later than the other change to the same relation, but not the reason.
    set(&mut all[0], id('1'), "type", to('5'));
    set(&mut all[1], id('1'), "target", to('c'));
    let sent = whole(&all[1]);
    let merged = take(&mut all[0], &sent);
    assert_eq!(merged.returned, [(id('c'), "two".into())]);
}

#[test]
fn what_comes_back_names_who_moved_something_to_it() {
    let mut all = computers(2);
    let delete = |at| vec![Operation::Delete { id: id(at) }];
    set(&mut all[0], id('1'), "target", to('c'));
    apply(&mut all[0], delete('c')).unwrap();
    // Only the second change, made here, is unknown to who deleted the concept.
    apply(&mut all[1], delete('c')).unwrap();
    let fields = [("type".into(), None)].into();
    apply(
        &mut all[1],
        vec![Operation::Update {
            id: id('1'),
            fields,
        }],
    )
    .unwrap();
    let sent = whole(&all[0]);
    let merged = take(&mut all[1], &sent);
    assert_eq!(merged.returned, [(id('c'), "one".into())]);
}

#[test]
fn what_was_deleted_and_made_again_by_who_knew_is_not_told() {
    let create = Operation::Create {
        type_name: "membership".into(),
        id: None,
        fields: [("project".into(), to('d')), ("concept".into(), to('a'))].into(),
    };
    for (deleted, create) in [(id('a'), None), (member('d', 'a'), Some(create))] {
        let mut all = computers(2);
        let delete = Operation::Delete {
            id: deleted.clone(),
        };
        apply(&mut all[0], vec![delete]).unwrap();
        exchange(&mut all);
        match create {
            Some(create) => apply(&mut all[0], vec![create]).unwrap(),
            None => drop(all[0].undo(0).unwrap()),
        }
        let sent = whole(&all[0]);
        assert_eq!(take(&mut all[1], &sent).returned, []);
        assert!(all[1].records.contains_key(&deleted));
    }
}

#[test]
fn what_comes_back_is_told_also_when_the_other_learned_of_it_later() {
    let mut all = computers(2);
    apply(&mut all[0], vec![Operation::Delete { id: id('a') }]).unwrap();
    set(&mut all[1], id('a'), "name", text("Two"));
    // It learns of the deletion before it sends what it had written, and goes on.
    let sent = whole(&all[0]);
    assert_eq!(take(&mut all[1], &sent).returned, []);
    set(&mut all[1], id('a'), "name", text("Three"));
    let sent = whole(&all[1]);
    let merged = take(&mut all[0], &sent);
    assert_eq!(merged.returned, [(id('a'), "two".into())]);
}

#[test]
fn what_is_made_again_twice_is_not_told_to_who_deleted_it_first() {
    let mut all = computers(3);
    let delete = || vec![Operation::Delete { id: id('a') }];
    let again = || {
        let fields = [("name".into(), text("Again"))].into();
        let (type_name, id) = ("concept".into(), Some(id('a')));
        vec![Operation::Create {
            type_name,
            id,
            fields,
        }]
    };
    let new = |document: &Document| {
        let mut folder = Vec::new();
        send(document, false, &mut folder);
        folder.remove(0).2
    };
    apply(&mut all[1], delete()).unwrap();
    let sent = whole(&all[1]);
    take(&mut all[0], &sent);
    apply(&mut all[0], again()).unwrap();
    // Three doesn't have what Two sent.
    let sent = new(&all[0]);
    take(&mut all[2], &sent);
    apply(&mut all[2], delete()).unwrap();
    apply(&mut all[2], again()).unwrap();
    let sent = new(&all[2]);
    assert_eq!(take(&mut all[1], &sent).returned, []);
    assert!(all[1].records.contains_key(&id('a')));
}

#[test]
fn what_only_a_change_elsewhere_keeps_is_told_also_once_edited() {
    let mut all = computers(3);
    apply(&mut all[0], vec![Operation::Delete { id: id('a') }]).unwrap();
    let sent = whole(&all[0]);
    take(&mut all[2], &sent);
    set(&mut all[1], pin('d', 'a'), "x", Value::Number(5.0));
    take(&mut all[1], &sent);
    // Two now knows of the deletion, but it isn't what made the concept again.
    set(&mut all[1], id('a'), "name", text("Two"));
    let sent = whole(&all[1]);
    let returned = take(&mut all[2], &sent).returned;
    assert!(returned.contains(&(id('a'), "two".into())), "{returned:?}");
}

#[test]
fn a_reference_comes_back_with_what_it_points_to() {
    let mut all = computers(2);
    set(&mut all[0], id('d'), "group", to('4'));
    exchange(&mut all);
    apply(&mut all[0], vec![Operation::Delete { id: id('4') }]).unwrap();
    set(&mut all[0], id('d'), "name", text("One"));
    set(&mut all[1], id('4'), "name", text("Two"));
    exchange(&mut all);
    for document in &all {
        assert_eq!(
            document.records[&id('d')].reference("group"),
            Some(&id('4'))
        );
    }
}

#[test]
fn both_ends_of_a_relation_are_one_value() {
    let mut all = computers(2);
    set(&mut all[0], id('1'), "source", to('c'));
    set(&mut all[1], id('1'), "target", to('c'));
    exchange(&mut all);
    for document in &all {
        let ends = ["source", "target"].map(|end| document.records[&id('1')].reference(end));
        assert_eq!(ends, [Some(&id('a')), Some(&id('c'))]);
    }
}

#[test]
fn moving_a_relation_leaves_its_type() {
    let mut all = computers(2);
    let clear = Operation::Update {
        id: id('1'),
        fields: [("type".into(), None)].into(),
    };
    assert!(all[0].records[&id('1')].reference("type").is_some());
    apply(&mut all[0], vec![clear]).unwrap();
    set(&mut all[1], id('1'), "target", to('c'));
    exchange(&mut all);
    for document in &all {
        let found = ["target", "type"].map(|name| document.records[&id('1')].reference(name));
        assert_eq!(found, [Some(&id('c')), None]);
    }
}

#[test]
fn of_identical_relations_the_hidden_one_does_not_appear_later() {
    let mut all = computers(2);
    for (document, at) in iter::zip(&mut all, ['6', '7']) {
        relate(document, at, 'c');
    }
    exchange(&mut all);
    assert!(!all[1].records.contains_key(&id('7')));
    set(&mut all[1], id('6'), "source", to('b'));
    exchange(&mut all);
    for document in &all {
        check(document);
        assert!(!document.records.contains_key(&id('7')));
    }
}

#[test]
fn relations_can_become_identical_in_the_merge_that_changes_one() {
    let mut all = computers(2);
    let delete = |at| vec![Operation::Delete { id: id(at) }];
    apply(&mut all[0], delete('3')).unwrap();
    // It ends where it was, so only its marks are new, and in the same merge its type goes.
    set(&mut all[1], id('2'), "source", to('c'));
    set(&mut all[1], id('2'), "source", to('a'));
    apply(&mut all[1], delete('5')).unwrap();
    exchange(&mut all);
    for document in &all {
        check(document);
        assert!(!document.records.contains_key(&id('2')));
    }
}

/// The one way to lose a change, which the rules leave.
#[test]
fn what_both_moved_goes_with_what_both_deleted() {
    let mut all = computers(2);
    for (document, end) in iter::zip(&mut all, ["source", "target"]) {
        set(document, id('1'), end, to('c'));
        apply(document, vec![Operation::Delete { id: id('a') }]).unwrap();
    }
    assert!(all[0].records.contains_key(&id('1')));
    exchange(&mut all);
    for document in &all {
        assert!(!document.records.contains_key(&id('1')));
    }
}

#[test]
fn undo_does_not_go_past_what_a_merge_changed() {
    let mut all = computers(2);
    for operation in [
        note("One"),
        write(id('b'), Some("One")),
        write(id('d'), Some("One")),
    ] {
        apply(&mut all[0], vec![operation]).unwrap();
    }
    apply(&mut all[1], vec![write(id('b'), Some("Two"))]).unwrap();
    let sent = whole(&all[1]);
    take(&mut all[0], &sent);
    let left: Vec<_> = all[0]
        .undo
        .iter()
        .flat_map(|step| step.changes.keys())
        .collect();
    assert_eq!(left, [&id('d')]);
}

#[test]
fn an_undo_that_a_merge_made_invalid_changes_nothing() {
    let mut all = computers(2);
    let concept = Operation::Create {
        type_name: "concept".into(),
        id: Some(id('f')),
        fields: [("name".into(), text(""))].into(),
    };
    apply(&mut all[0], vec![note("One")]).unwrap();
    apply(&mut all[0], vec![concept]).unwrap();
    exchange(&mut all);
    relate(&mut all[1], '7', 'f');
    let sent = whole(&all[1]);
    take(&mut all[0], &sent);

    let before = (all[0].records.clone(), all[0].marked.clone());
    let error = all[0].undo(0).unwrap_err();
    assert_eq!(error.code, ErrorCode::OutdatedStep);
    assert!(error.message.contains(&*id('7')), "{error}");
    assert_eq!(changed(&before, &all[0]), []);
    // The one before it is gone too, or it could undo half of what followed.
    assert_eq!(all[0].undo(0), Ok(vec![]));
}

#[test]
fn a_merge_that_is_not_valid_changes_nothing() {
    let mut all = computers(2);
    let mut refused = |at: Id, change: &dyn Fn(&mut Marked)| {
        let (seen, mut marked) = whole(&all[1]);
        let known = marked
            .values()
            .find(|it| *it.type_name == *"relation")
            .unwrap()
            .clone();
        change(marked.entry(at).or_insert(known));
        // Something fine too, which mustn't stay.
        let name = marked
            .get_mut(&id('d'))
            .unwrap()
            .fields
            .get_mut("name")
            .unwrap();
        *name = (
            Some(text("New")),
            Mark {
                time: 99,
                computer: "two".into(),
            },
        );
        let before = (
            all[0].records.clone(),
            all[0].marked.clone(),
            all[0].seen.clone(),
        );
        let error = all[0].merge(Some(0), &seen, marked).unwrap_err();
        assert_eq!(
            (&all[0].records, &all[0].marked, &all[0].seen),
            (&before.0, &before.1, &before.2)
        );
        error.code
    };
    let with = |field: &'static str, value: Value, time| {
        move |marked: &mut Marked| {
            let mark = Mark {
                time,
                computer: "two".into(),
            };
            marked
                .fields
                .insert(field.into(), (Some(value.clone()), mark));
        }
    };
    let kind = |marked: &mut Marked| marked.type_name = "other.type".into();
    let group = |marked: &mut Marked| *marked = Marked::new("group".into());
    let nameless = |marked: &mut Marked| {
        let name = marked.fields.get_mut("name").unwrap();
        name.0 = None;
        name.1.time = 9;
    };
    let noted = |marked: &mut Marked| {
        let (time, text) = (9, Some("One".into()));
        let originals = Originals::new();
        let version = Version {
            time,
            text,
            originals,
        };
        marked.note.versions.insert("two".into(), version);
    };
    for (at, change, code) in [
        (
            id('4'),
            &noted as &dyn Fn(&mut Marked),
            ErrorCode::InvalidValue,
        ),
        (pin('d', 'a'), &noted, ErrorCode::InvalidValue),
        (
            id('a'),
            &with("note", text("One"), 9),
            ErrorCode::InvalidValue,
        ),
        (
            id('6'),
            &kind as &dyn Fn(&mut Marked),
            ErrorCode::UnknownRecordType,
        ),
        (id('a'), &group, ErrorCode::AlreadyExists),
        (id('a'), &nameless, ErrorCode::MissingField),
        (
            id('a'),
            &with("label", text(""), 9),
            ErrorCode::UnknownField,
        ),
        (
            id('a'),
            &with("name", Value::Bool(true), 9),
            ErrorCode::InvalidValue,
        ),
        (
            id('a'),
            &with("name", text(""), i64::MAX),
            ErrorCode::InvalidValue,
        ),
        (
            id('1'),
            &with("target", to('a'), 9),
            ErrorCode::SelfRelation,
        ),
        (
            id('1'),
            &with("target", to('d'), 9),
            ErrorCode::MissingReference,
        ),
        (
            member('d', 'a'),
            &with("concept", to('b'), 9),
            ErrorCode::InvalidId,
        ),
    ] {
        assert_eq!(refused(at, change), code);
    }
}

#[test]
fn a_clock_far_ahead_is_refused() {
    const YEAR: i64 = 366 * 24 * 60 * 60 * 1000;
    let mut all = computers(2);
    let ahead = |document: &mut Document, now| {
        let write = |mut it: Transaction| {
            let result = it.apply(vec![note("Ahead")], &Permissions::All);
            (it, result)
        };
        let made = document.transaction(now, Author::Person, "test".into(), None, write);
        made.unwrap();
        whole(document)
    };
    let (seen, marked) = ahead(&mut all[1], YEAR + 1);
    let error = all[0].merge(Some(0), &seen, marked.clone()).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidValue);
    assert!(error.message.contains("clock"), "{error}");
    // Its own document opens anyway.
    computer("two").merge(None, &seen, marked).unwrap();

    // What is written after something still accepted is accepted too, a moment later.
    let mut all = computers(2);
    let sent = ahead(&mut all[1], YEAR);
    take(&mut all[0], &sent);
    apply(&mut all[0], vec![note("Later")]).unwrap();
    let (seen, marked) = whole(&all[0]);
    all[1].merge(Some(1), &seen, marked).unwrap();
}

#[test]
fn a_new_declaration_deletes_for_good_what_was_hidden() {
    let mut all = computers(2);
    let delete = |id| Operation::Delete { id };
    // Hidden with its project, but changed: only that keeps the concept.
    set(&mut all[1], pin('d', 'a'), "x", Value::Number(5.0));
    let others = [pin('d', 'b'), pin('e', 'a'), id('d')].map(delete);
    apply(&mut all[1], others.into()).unwrap();
    apply(&mut all[0], vec![delete(id('a'))]).unwrap();
    exchange(&mut all);
    assert!(all[0].records.contains_key(&id('a')));
    assert!(!all[0].records.contains_key(&pin('d', 'a')));
    declared_anew(all);
}

#[test]
fn a_document_opens_after_a_declaration_with_other_ids() {
    let mut document = computers(1).remove(0);
    let pins = [pin('d', 'a'), pin('d', 'b'), pin('e', 'a')];
    let delete = pins.map(|id| Operation::Delete { id });
    apply(&mut document, delete.into()).unwrap();
    let declared = RecordType {
        version: 2,
        fields: BTreeMap::new(),
        key: Vec::new(),
    };
    document
        .declare(0, "test.pin".into(), declared.clone())
        .unwrap();
    let mut saved = computer("one");
    saved.declare(0, "test.pin".into(), declared).unwrap();
    let (seen, marked) = whole(&document);
    saved.merge(None, &seen, marked).unwrap();
    assert_eq!(saved.records, document.records);
}

#[test]
fn a_concept_is_hidden_until_its_name_arrives() {
    let (seen, marked) = whole(&start());
    let mut nameless = marked[&id('a')].clone();
    nameless.fields.remove("name").unwrap();
    let mut late = computer("late");
    take(&mut late, &(Seen::new(), [(id('a'), nameless)].into()));
    assert!(late.records.is_empty());
    take(&mut late, &(seen, marked));
    assert!(late.records.contains_key(&id('a')));
}

#[test]
fn a_target_that_arrives_later_is_checked_too() {
    let (seen, mut marked) = whole(&start());
    marked.retain(|known, _| *known == id('1'));
    let mut late = computer("late");
    take(&mut late, &(Seen::new(), marked));
    assert!(late.records.is_empty());
    let group = [(id('a'), Marked::new("group".into()))].into();
    let error = late.merge(Some(0), &seen, group).unwrap_err();
    assert_eq!(error.code, ErrorCode::MissingReference);
    // Also if it is made here, or the document wouldn't open again.
    let create = |type_name: &str| Operation::Create {
        type_name: type_name.into(),
        id: Some(id('a')),
        fields: [("name".into(), text(""))].into(),
    };
    let error = apply(&mut late, vec![create("group")]).unwrap_err();
    assert_eq!(error.code, ErrorCode::MissingReference);
    apply(&mut late, vec![create("concept")]).unwrap();
}

#[test]
fn what_needs_itself_stays_deleted() {
    let kind = FieldKind::Ref("test.loop".into());
    let needed = Field {
        kind,
        required: true,
    };
    let declared = RecordType {
        version: 1,
        fields: [("next".into(), needed)].into(),
        key: vec![],
    };
    let mut document = computer("one");
    document
        .declare(0, "test.loop".into(), declared.clone())
        .unwrap();
    let create = Operation::Create {
        type_name: "test.loop".into(),
        id: Some(id('a')),
        fields: [("next".into(), to('a'))].into(),
    };
    apply(&mut document, vec![create]).unwrap();
    apply(&mut document, vec![Operation::Delete { id: id('a') }]).unwrap();
    let mut late = computer("late");
    late.declare(0, "test.loop".into(), declared).unwrap();
    take(&mut late, &whole(&document));
    assert!(late.records.is_empty());
}
