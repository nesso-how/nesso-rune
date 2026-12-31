//! A computer that gives what it wrote to another name, when it can't go on with its own.

use super::*;

const FAR: i64 = 3 * MOST_AHEAD;

/// Without the marks of the notes, which change.
fn shown(document: &Document) -> Vec<(Record, Vec<Option<Arc<str>>>)> {
    let records = document.records.values().map(|record| {
        let mut record = Record::clone(record);
        let texts = mem::take(&mut record.originals).into_values();
        (record, texts.collect())
    });
    records.collect()
}

fn joined(document: &Document, others: &[Document]) -> Document {
    let mut all = computer("late");
    for document in others.iter().chain([document]) {
        let (seen, marked) = whole(document);
        all.merge(None, &seen, marked).unwrap();
        check(&all);
    }
    all
}

/// The first computer takes what the others write, and sends what it has only after `after` changes.
/// Half of the time its clock is far ahead from then on; otherwise what it wrote since is given
/// away.
fn run(ahead: bool, after: usize, moves: usize, story: Vec<(Index, i64, Action)>) {
    let mut all = computers(3);
    let (mut time, mut known) = (1000, 0);
    for (at, (who, wait, action)) in story.into_iter().enumerate() {
        time += wait + 1;
        let who = who.index(3);
        if ahead && at == moves {
            all[0].move_to("one-again".into());
        }
        let now = time
            + if ahead && who == 0 && at >= after {
                FAR
            } else {
                0
            };
        match action {
            Action::Change(batch) => {
                drop(
                    all[who].transaction(now, Author::Person, "test".into(), None, |mut it| {
                        let result = it.apply(batch, &Permissions::All);
                        (it, result)
                    }),
                )
            }
            Action::Undo => drop(all[who].undo(now)),
            Action::Redo => drop(all[who].redo(now)),
            Action::Send(_) | Action::TakeHalf(_) => {}
            Action::Take(from) => {
                let from = 1 + from.index(2);
                if from != who {
                    let sent = whole(&all[from]);
                    all[who].merge(Some(time), &sent.0, sent.1).unwrap();
                }
            }
        }
        if at + 1 == after {
            known = all[0].seen.get("one").copied().unwrap_or_default();
            let sent = whole(&all[0]);
            all[1].merge(Some(time), &sent.0, sent.1).unwrap();
        }
    }
    time += 1;

    let (first, others) = all.split_first_mut().unwrap();
    let before = (whole(first), shown(first), joined(first, others));
    let limit = if ahead { time + MOST_AHEAD } else { known };
    let to = [("one", "new"), ("one-again", "new-again")];
    let to = to.map(|(from, to)| (from.into(), (limit, to.into())));
    let ids = first.hand_over(&to.into(), ahead.then_some(time), &mut []);
    let same = |id: &&Id| before.0.1[*id] == first.marked[*id];
    let changed = first.marked.keys().filter(|id| !same(id));
    assert_eq!(ids, changed.cloned().collect::<Vec<_>>());
    assert_eq!(shown(first), before.1);
    check(first);
    assert!(first.computer.starts_with("new"));
    let times = first.marked.values().flat_map(Marked::times);
    let last = times.chain(first.seen.iter().map(|(it, time)| (it, *time)));
    let last: Vec<_> = last.collect();
    assert!(last.iter().all(|it| it.1 < FAR && it.1 <= first.latest));
    let stays = |(from, time): &(&Computer, i64)| !from.starts_with("one") || *time <= known;
    assert!(last.iter().all(stays) || ahead);

    // The others take it as if nothing had happened, and so what is written next.
    assert_eq!(shown(&joined(first, others)), shown(&before.2));
    drop(first.undo(time));
    check(first);
    let write = |mut it: Transaction| {
        let result = it.apply(vec![write(id('a'), Some("Next"))], &Permissions::All);
        (it, result)
    };
    drop(first.transaction(time, Author::Person, "test".into(), None, write));
    check(first);
    let sent = whole(first);
    others[0].merge(Some(time), &sent.0, sent.1).unwrap();
    check(&others[0]);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, rng_seed: RngSeed::Fixed(1), ..Default::default() })]

    #[test]
    fn what_was_given_to_another_name_joins_as_before(
        ahead in any::<bool>(),
        after in 0_usize..40,
        moves in 0_usize..40,
        story in story(),
    ) {
        run(ahead, after, moves, story);
    }
}

/// Of what was written at the same time, the name of the computer decides which comes first.
#[test]
fn a_new_name_can_change_the_order_of_a_note() {
    for notes in [[Some(""), None], [Some("One"), Some("Two")]] {
        let mut all = computers(2);
        apply(&mut all[0], vec![write(id('a'), Some("Before"))]).unwrap();
        exchange(&mut all);
        let known = all[0].seen["one"];
        for (document, note) in iter::zip(&mut all, notes) {
            apply(document, vec![write(id('a'), note)]).unwrap();
        }
        exchange(&mut all);
        apply(&mut all[0], vec![Operation::Accept { id: id('a') }]).unwrap();
        let rename = Operation::Update {
            id: id('a'),
            fields: [("name".into(), Some(text("Renamed")))].into(),
        };
        apply(&mut all[0], vec![rename]).unwrap();
        let before = shown(&all[0]);
        all[0].hand_over(&[("one".into(), (known, "z".into()))].into(), None, &mut []);
        assert_ne!(shown(&all[0]), before);
        check(&all[0]);
        // Or it would put back the note of before, too.
        assert_eq!(all[0].undo(0), Ok(vec![]));
    }
}

#[test]
fn a_document_that_starts_over_deletes_nothing() {
    let mut all = computers(2);
    let revision = |document: &Document| document.revision(&("concept".into(), None));
    let before = revision(&all[0]);
    all[0].start_over("new".into());
    assert!(all[0].records.is_empty() && all[0].seen.is_empty());
    assert!(revision(&all[0]) > before);
    check(&all[0]);
    let records = all[1].records.clone();
    exchange(&mut all);
    assert_eq!(all[0].records, records);
    assert_eq!(all[1].records, records);
}
