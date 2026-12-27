//! What random histories meet too rarely, or don't explain.

use super::*;
use crate::commands::{Caller, person};
use nesso_core::{Field, FieldKind, Visit};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, sync::mpsc::RecvTimeoutError};

/// Two that share a document.
fn pair() -> [Machine; 2] {
    sharing(2).try_into().ok().unwrap()
}

fn name(machine: &Machine, of: char) -> Option<String> {
    let record = machine.document().get(&id(of))?;
    Some(record.text("name")?.to_owned())
}

fn alone(name: &str) -> Machine {
    let mut machine = Machine::new();
    machine.apply(vec![concept(id('9'), name)]);
    machine
}

fn copy(from: &Machine, to: &Machine) {
    carry(from, to, || Fault::None);
}

fn sql(machine: &mut Machine, sql: &'static str) {
    machine
        .storage()
        .run_on_writer(move |db| db.execute_batch(sql).unwrap());
}

#[test]
fn a_failed_save_does_not_run_on_disk_work() {
    let mut machine = Machine::new();
    sql(
        &mut machine,
        "CREATE TRIGGER stop BEFORE INSERT ON records
         BEGIN SELECT RAISE(FAIL, 'cannot save records'); END;",
    );
    machine.apply(vec![concept(id('a'), "unsaved")]);
    let storage = machine.storage();
    let result = storage.on_disk(|db| {
        db.execute("UPDATE link SET number = 42", [])?;
        Ok(())
    });
    assert!(result.is_err());
    let number: i64 = storage.run_on_writer(|db| {
        db.query_row("SELECT number FROM link", [], |row| row.get(0))
            .unwrap()
    });
    assert_ne!(number, 42);
}

#[track_caller]
fn same(all: &[Machine]) {
    for machine in all {
        assert_eq!(content(machine.document()).0, content(all[0].document()).0);
    }
}

#[test]
fn a_change_is_sent_soon_and_a_long_series_now_and_then() {
    let mut one = Machine::linked();
    one.wait(0);
    assert_eq!(one.files(), ["1.full.json"]);
    one.apply(vec![concept(id('a'), "first")]);
    one.wait(0);
    assert!(one.status().sending);
    one.wait(QUIET - 1);
    assert_eq!(one.files().len(), 1);
    one.wait(1);
    assert_eq!(one.files(), ["1.full.json", "2.json"]);
    assert!(!one.status().sending);

    // Someone who never stops for five seconds.
    for at in 0..21 {
        one.apply(vec![rename(id('a'), &at.to_string())]);
        one.wait(3 * SECOND);
        assert_eq!(one.files().len(), if at < 19 { 2 } else { 3 }, "{at}");
    }
    // Nothing more to send, however long it is.
    one.round();
    let files = one.files();
    (0..50).for_each(|_| one.wait(MINUTE));
    assert_eq!(one.files(), files);

    // Closing sends the rest without waiting, but only if there is something.
    one.apply(vec![rename(id('a'), "last")]);
    one.finish();
    assert_eq!(one.files().len(), files.len() + 1);
    one.wait(0);
    one.finish();
    assert_eq!(one.files().len(), files.len() + 1);
}

#[test]
fn a_full_file_takes_the_place_of_those_before() {
    let mut all = pair();
    let long = "x".repeat(40_000);
    for at in 0..3 {
        all[0].apply(vec![rename(id('a'), &format!("{at}{long}"))]);
        all[0].wait(MINUTE);
        copy(&all[0], &all[1]);
    }
    let before = all[0].files();
    let (full, rest) = before.split_last().unwrap();
    assert!(full.ends_with(".full.json") && rest.len() > 2, "{before:?}");
    all[0].apply(vec![rename(id('b'), "after")]);
    all[0].wait(MINUTE);
    let after = all[0].files();
    assert_eq!((&after[0], after.len()), (full, 2));
    // The other had read only the first ones, which are gone.
    copy(&all[0], &all[1]);
    settle(&mut all);
    assert_eq!(name(&all[1], 'b').as_deref(), Some("after"));
    same(&all);

    all[0].storage().send_everything();
    all[0].wait(0);
    assert!(all[0].files().last().unwrap().ends_with(".full.json"));
}

#[test]
fn stopping_at_any_step_of_writing_neither_loses_nor_repeats() {
    for step in 0..3 {
        let mut all = pair();
        let computer = all[0].document().computer().clone();
        all[0].apply(vec![rename(id('a'), "new")]);
        // It stops once the file is there, before remembering it.
        sql(
            &mut all[0],
            "CREATE TRIGGER stop BEFORE UPDATE OF number ON link
             BEGIN SELECT RAISE(ABORT, 'stopped'); END",
        );
        all[0].wait(MINUTE);
        assert!(matches!(all[0].trouble(), Some(Trouble::Failed(_))));
        sql(&mut all[0], "DROP TRIGGER stop");
        let written = all[0].files().pop().unwrap();
        let file = all[0].own_folder().join(&written);
        // Or before giving the file its name, or while writing it.
        if step < 2 {
            let part = file.with_file_name(format!("~{}", written.replace("json", "tmp")));
            fs::rename(&file, &part).unwrap();
            if step == 0 {
                fs::write(&part, "{\"form").unwrap();
            }
        }
        all[0].reopen();
        settle(&mut all);
        assert_eq!(*all[0].document().computer(), computer, "{step}");
        assert!(file.exists(), "{step}");
        assert!(!all[0].files().iter().any(|it| it.starts_with('~')));
        assert_eq!(name(&all[1], 'a').as_deref(), Some("new"), "{step}");
    }
}

#[test]
fn a_file_counts_as_read_only_together_with_what_was_in_it() {
    let mut all = pair();
    all[0].apply(vec![rename(id('a'), "new")]);
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].wait(MINUTE);
    let (queue, sent) = channel();
    let queue = std::mem::replace(&mut all[1].storage().queue, queue);
    assert!(all[1].receive());
    let writes: Vec<_> = sent.try_iter().collect();
    // One message is one transaction.
    let [Message::Write(changes)] = &writes[..] else {
        panic!("{} messages", writes.len())
    };
    let has = |table| changes.iter().any(|it| it.key().0 == table);
    assert!(["read", "records", "computers"].into_iter().all(has));
    all[1].storage().queue = queue;
}

#[test]
fn what_arrives_next_is_told_too() {
    let mut all = pair();
    for at in 0..2 {
        all[0].apply(vec![rename(id('a'), &at.to_string())]);
        all[0].wait(MINUTE);
    }
    copy(&all[0], &all[1]);
    all[1].wait(MINUTE);
    assert!(std::mem::take(&mut *all[1].status.lock().unwrap()).arrived);
    assert!(all[1].receive());
    all[1].wait(0);
    assert!(all[1].status().arrived);
    settle(&mut all);

    // Also after a file that changes nothing of the computers in the folder.
    let mut all = sharing(3);
    all[2].apply(vec![rename(id('a'), "from who left")]);
    all[2].wait(MINUTE);
    copy(&all[2], &all[1]);
    all[1].round();
    all[1].storage().send_everything();
    all[1].wait(0);
    all[1].apply(vec![rename(id('b'), "after")]);
    all[1].wait(MINUTE);
    fs::remove_dir_all(all[0].folder_of(&all[2])).unwrap();
    copy(&all[1], &all[0]);
    all[0].wait(MINUTE);
    assert!(std::mem::take(&mut *all[0].status.lock().unwrap()).arrived);
    assert!(all[0].receive());
    all[0].wait(0);
    assert!(all[0].status().arrived);
}

#[test]
fn a_file_is_not_taken_in_again() {
    let mut all = pair();
    // Not even while the disk is full, so nothing remembers that it was read.
    let long = "long ".repeat(20_000);
    all[0].apply(vec![rename(id('a'), &long)]);
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].storage().limit(1);
    all[1].wait(MINUTE);
    assert!(all[1].receive());
    all[1].wait(MINUTE);
    assert!(!all[1].status().arrived);
    all[1].storage().limit(1_000_000);
    all[1].storage().retry();
    settle(&mut all);
    same(&all);
}

#[test]
fn stopping_while_taking_in_goes_on_where_it_was() {
    let mut all = pair();
    let ids = |at: usize| -> Id { format!("{at:08}-0000-4000-8000-000000000000").into() };
    let many = 3 * PART;
    let batch = (0..many).map(|at| concept(ids(at), "many"));
    all[0].apply(batch.collect());
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    let position = |machine: &mut Machine| {
        machine.storage().run_on_writer(|db| {
            let query = "SELECT number FROM read";
            db.query_row(query, [], |row| row.get::<_, i64>(0)).unwrap()
        })
    };
    let before = (position(&mut all[1]), all[1].document().seen().clone());
    all[1].wait(MINUTE);
    assert!(all[1].status().arrived);
    assert!(all[1].receive() && all[1].receive());
    let there = content(all[1].document()).0.len();
    assert!(there > many / 2 && there < many);
    assert_eq!(
        (position(&mut all[1]), all[1].document().seen().clone()),
        before
    );
    all[1].stop();
    assert_eq!(content(all[1].document()).0.len(), there);
    settle(&mut all);
    same(&all);
    assert!(position(&mut all[1]) > before.0);
}

#[test]
fn a_full_file_brings_also_what_its_author_has_in_part() {
    let mut all = sharing(3);
    let author = all[0].document().computer().clone();
    let batch = (0..2 * PART).map(|at| concept(numbered(at), "many"));
    all[0].apply(batch.collect());
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].wait(MINUTE);
    assert!(all[1].receive());
    let there = content(all[1].document()).0.len();
    // The rest is gone with its author.
    all[1].stop();
    fs::remove_dir_all(all[1].shared.0.join(&*author)).unwrap();
    all[1].storage().send_everything();
    all[1].round();
    copy(&all[1], &all[2]);
    all[2].round();
    assert!(there > PART / 2 && there < 2 * PART);
    assert_eq!(content(all[2].document()).0.len(), there);
}

#[test]
fn someone_can_write_between_the_parts() {
    let mut all = pair();
    all[0].apply(vec![
        Operation::Delete { id: id('a') },
        rename(id('b'), "one"),
    ]);
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].wait(MINUTE);
    all[1].apply(vec![rename(id('a'), "two"), rename(id('c'), "two")]);
    all[1].round();
    // It had been deleted there, and is there again: only who deletes is told.
    let two = all[1].document().computer().clone();
    assert!(all[1].returned.is_empty());
    settle(&mut all);
    assert_eq!(all[0].returned, [(id('a'), two)]);
    assert_eq!(name(&all[0], 'a').as_deref(), Some("two"));
    same(&all);
}

#[test]
fn an_older_copy_of_the_document_is_another_computer() {
    let mut all = pair();
    all[0].apply(vec![rename(id('a'), "sent")]);
    all[0].round();
    all[0].close();
    let database = all[0].data.0.join("nesso.db");
    let older = fs::read(&database).unwrap();
    all[0].open();
    all[0].apply(vec![
        rename(id('a'), "after the copy"),
        concept(id('7'), "new"),
    ]);
    settle(&mut all);
    let first = all[0].document().computer().clone();

    // It writes before it can know, and so with the times that it used after the copy.
    all[0].close();
    fs::write(&database, older).unwrap();
    all[0].open();
    assert_eq!(*all[0].document().computer(), first);
    all[0].apply(vec![rename(id('b'), "with the old name")]);
    settle(&mut all);
    assert_ne!(*all[0].document().computer(), first);
    for machine in &all {
        assert_eq!(name(machine, 'a').as_deref(), Some("after the copy"));
        assert_eq!(name(machine, 'b').as_deref(), Some("with the old name"));
        assert_eq!(name(machine, '7').as_deref(), Some("new"));
    }
    same(&all);
}

#[test]
fn two_copies_that_write_the_same_number_keep_both_notes() {
    let note = |note: &str| Operation::Update {
        id: id('a'),
        fields: [("note".into(), Some(text(note)))].into(),
    };
    let mut all = pair();
    all[0].apply(vec![note("before")]);
    settle(&mut all);
    all[0].close();
    let database = all[0].data.0.join("nesso.db");
    let older = fs::read(&database).unwrap();
    all[0].open();
    all[0].apply(vec![note("one")]);
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    let file = all[0].own_folder().join(all[0].files().last().unwrap());
    let first = fs::read(&file).unwrap();

    all[0].close();
    fs::write(&database, older).unwrap();
    fs::remove_file(&file).unwrap();
    all[0].open();
    all[0].apply(vec![note("two")]);
    all[0].wait(MINUTE);
    // The service keeps the first of the two.
    assert_ne!(fs::read(&file).unwrap(), first);
    fs::write(&file, first).unwrap();
    all[0].apply(vec![rename(id('b'), "next")]);
    settle(&mut all);
    same(&all);
    let shown = all[1].document().get(&id('a')).unwrap().text("note");
    let mut lines: Vec<_> = shown.unwrap().split('\n').collect();
    lines.sort_unstable();
    assert_eq!(lines, ["one", "two"]);
}

#[test]
fn a_computer_whose_files_are_gone_writes_all_again() {
    let mut all = pair();
    let folder = all[0].own_folder();
    for gone in [folder.clone(), folder.join(all[0].files().last().unwrap())] {
        let first = all[0].document().computer().clone();
        if gone.is_dir() {
            fs::remove_dir_all(&gone).unwrap();
        } else if gone.exists() {
            fs::remove_file(&gone).unwrap();
        }
        all[0].apply(vec![rename(id('a'), &gone.to_string_lossy())]);
        settle(&mut all);
        let folder = all[0].own_folder();
        assert!(files(&folder)[0].ends_with(".full.json"));
        if gone.extension().is_none() {
            assert_ne!(*all[0].document().computer(), first);
        }
        same(&all);
    }
}

#[test]
fn a_document_joins_what_is_in_the_folder() {
    // An empty one takes it without asking.
    let mut all = sharing(2);
    same(&all);

    // With something in both, it asks, and until then nothing changes.
    let mut third = alone("mine");
    copy(&all[0], &third);
    let before = (content(third.document()), third.data.files());
    let names = vec!["Studio".to_string()];
    assert_eq!(third.link(None), Ok(Some(names)));
    third.round();
    assert_eq!(content(third.document()), before.0);
    assert!(third.files().is_empty());
    assert_eq!(third.link(Some(Choice::AddMine)), Ok(None));
    all.push(third);
    settle(&mut all);
    assert_eq!(name(&all[0], '9').as_deref(), Some("mine"));
    assert_eq!(name(&all[2], 'a').as_deref(), Some(""));

    // Or the other way: what was here is in a backup, and isn't deleted for anyone.
    let mut fourth = alone("other");
    copy(&all[0], &fourth);
    fourth.storage().settle();
    let kept = backups(&fourth.data.0).unwrap().len();
    assert_eq!(fourth.link(Some(Choice::UseFolder)), Ok(None));
    assert!(content(fourth.document()).0.is_empty());
    let kept_now = backups(&fourth.data.0).unwrap();
    assert_eq!(kept_now.len(), kept + 1);
    all.push(fourth);
    settle(&mut all);
    same(&all);
    assert_eq!(name(&all[3], '9').as_deref(), Some("mine"));
}

#[test]
fn two_that_start_together_find_out_and_lose_nothing() {
    for choice in [Choice::AddMine, Choice::UseFolder] {
        let mut all = vec![alone("one"), alone("two")];
        for (machine, digit) in all.iter_mut().zip(['1', '2']) {
            machine.apply(vec![concept(id(digit), "only here")]);
            assert_eq!(machine.link(None), Ok(None));
            machine.round();
        }
        settle(&mut all);
        let is_lost = |it: &Machine| matches!(it.trouble(), Some(Trouble::OtherDocument));
        let lost = all.iter().position(is_lost).unwrap();
        assert!(!is_lost(&all[1 - lost]));
        // The other goes on, and this one neither reads nor writes.
        for machine in &mut all {
            machine.apply(vec![concept(id('c'), "later")]);
        }
        let files = all[lost].files();
        settle(&mut all);
        all[lost].apply(vec![rename(id('c'), "before closing")]);
        all[lost].wait(0);
        all[lost].finish();
        settle(&mut all);
        assert_eq!(all[lost].files(), files);
        assert!(is_lost(&all[lost]));

        // The other doesn't have to ask, also if its full file isn't on this disk now.
        let folder = all[1 - lost].own_folder();
        let (full, away) = (
            folder.join("1.full.json"),
            folder.join(".1.full.json.icloud"),
        );
        fs::rename(&full, &away).unwrap();
        assert_eq!(all[1 - lost].link(None), Ok(None));
        fs::rename(&away, &full).unwrap();
        assert!(all[lost].link(None).unwrap().is_some());
        assert_eq!(all[lost].link(Some(choice)), Ok(None));
        settle(&mut all);
        assert!(!all.iter().any(is_lost));
        same(&all);
        // Of what it had sent as the other document nothing is left.
        assert!(all.iter().all(|it| it.delay().is_none()));
        let both = ['1', '2'].map(|it| all[0].document().get(&id(it)).is_some());
        let kept = [lost != 0, lost != 1];
        assert_eq!(
            both,
            if choice == Choice::AddMine {
                [true; 2]
            } else {
                kept
            }
        );
    }
}

#[test]
fn a_folder_that_becomes_of_another_document_is_left_alone() {
    let mut all = pair();
    let mut other = alone("other");
    assert_eq!(other.link(None), Ok(None));
    other.round();
    let shared = all[0].shared.0.clone();
    fs::remove_dir_all(&shared).unwrap();
    fs::create_dir(&shared).unwrap();
    copy(&other, &all[0]);
    // Nobody knows yet of which document these are.
    let new = ["0123456789ab", "0123456789ac"].map(|it| shared.join(it));
    new.iter().for_each(|it| fs::create_dir(it).unwrap());
    let before = content(all[0].document());
    all[0].apply(vec![rename(id('a'), "here")]);
    all[0].round();
    assert_eq!(all[0].trouble(), Some(Trouble::OtherDocument));
    assert_eq!(fs::read_dir(&shared).unwrap().count(), 3);
    assert_eq!(content(all[0].document()).0.len(), before.0.len());
}

#[test]
fn a_document_without_records_never_takes_the_place_of_one_with_some() {
    let empty = {
        let mut machine = Machine::linked();
        machine.round();
        machine
    };
    let mut full = alone("mine");
    copy(&empty, &full);
    assert_eq!(full.link(None), Ok(None));
    let mut all = vec![empty, full];
    settle(&mut all);
    same(&all);
    assert_eq!(name(&all[0], '9').as_deref(), Some("mine"));
}

#[test]
fn a_folder_that_has_not_arrived_is_not_taken_for_empty() {
    let mut one = alone("one");
    one.link(None).unwrap();
    one.round();
    let folder = one.own_folder();
    let text = fs::read_to_string(folder.join("1.full.json")).unwrap();
    let try_with = |name: &str, content: &str| {
        let mut two = alone("two");
        let folder = two.folder_of(&one);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(name), content).unwrap();
        let result = two.link(None);
        two.round();
        assert!(two.files().is_empty());
        result
    };
    let not_ready = Err(ErrorCode::FolderNotReady);
    assert_eq!(try_with(".1.full.json.icloud", ""), not_ready);
    assert_eq!(try_with("1.full.json", &text[..50]), not_ready);
    assert_eq!(try_with("2.json", &text), not_ready);
    let newer = text.replace("\"format\":1", "\"format\":2");
    assert_eq!(try_with("1.full.json", &newer), Err(ErrorCode::NewerFormat));
    assert!(try_with("1.full.json", &text).unwrap().is_some());

    let mut two = Machine::new();
    fs::remove_dir(&two.shared.0).unwrap();
    assert_eq!(two.link(None), Err(ErrorCode::NoSharedFolder));
    assert!(!two.shared.0.exists());
}

#[test]
fn stopping_leaves_everything_and_it_can_start_again() {
    let mut all = pair();
    let (before, files) = (content(all[0].document()), all[0].shared.files());
    all[0].exchange = None;
    all[0].storage().unlink().unwrap();
    all[0].start();
    all[0].apply(vec![rename(id('a'), "while apart")]);
    all[0].round();
    assert_eq!(all[0].status().folder, PathBuf::new());
    assert_eq!(content(all[0].document()).0.len(), before.0.len());
    assert_eq!(all[0].shared.files(), files);

    let computer = all[0].document().computer().clone();
    assert_eq!(all[0].link(None), Ok(None));
    settle(&mut all);
    assert_eq!(*all[0].document().computer(), computer);
    assert_eq!(name(&all[1], 'a').as_deref(), Some("while apart"));
}

#[test]
fn leaving_a_folder_that_is_stuck_does_not_wait_for_it() {
    let (data, shared) = (Folder::new(), Folder::new());
    let mut storage = data.open().unwrap();
    let ((stuck, is_stuck), (release, released)) = (channel(), channel::<()>());
    let released = Mutex::new(released);
    storage.watch(move |status| {
        if !status.folder.as_os_str().is_empty() {
            stuck.send(None).ok();
            let end = released.lock().unwrap().recv_timeout(SOON);
            stuck.send(Some(end)).ok();
        }
    });
    storage.link(&shared.0, None).unwrap();
    assert_eq!(is_stuck.recv_timeout(SOON), Ok(None));
    storage.unlink_within(Duration::ZERO).unwrap();
    drop(release);
    let end = is_stuck.recv_timeout(SOON).unwrap();
    assert_eq!(end, Some(Err(RecvTimeoutError::Disconnected)));
    storage.close_well();
}

#[test]
fn whoever_was_stuck_in_a_folder_that_was_left_changes_nothing_more() {
    let mut all = pair();
    all[1].apply(vec![rename(id('a'), "sent")]);
    all[1].wait(MINUTE);
    copy(&all[1], &all[0]);
    let (mut late, _inbox) = all[0].exchange.take().unwrap();
    all[0].storage().unlink_within(Duration::ZERO).unwrap();
    let left = std::mem::replace(&mut all[0].shared, Folder::new());
    let files = left.files();
    assert_eq!(all[0].link(None), Ok(None));
    all[0].apply(vec![rename(id('b'), "elsewhere")]);
    let status = all[0].status();
    late.step(Some(Event::SendAll), all[0].now + MINUTE);
    late.finish();
    assert_eq!(all[0].status(), status);
    assert!(all[0].files().is_empty());
    assert_eq!(left.files(), files);
    all[0].round();
    assert_eq!((all[0].trouble(), all[0].files().len()), (None, 1));
}

fn node(of: char, x: f64) -> [Operation; 2] {
    let ends = [("project", id('f')), ("concept", id(of))];
    let ends = ends.map(|(name, id)| (name, Value::Ref(id)));
    let membership: Id = format!("membership:{}:{}", id('f'), id(of)).into();
    let of_node = [
        ("membership", Value::Ref(membership.clone())),
        ("x", Value::Number(x)),
    ];
    let node = format!("test.node:{membership}").into();
    [
        create("membership", membership, fields(ends)),
        create("test.node", node, fields(of_node)),
    ]
}

#[test]
fn what_another_version_of_a_plugin_wrote_waits_for_it() {
    let newer = || RecordType {
        version: 4,
        ..node_type()
    };
    let mut all = sharing(2);
    all[0]
        .storage()
        .declare("test.node".into(), newer())
        .unwrap();
    all[0].apply(node('a', 1.0).into());
    all[0].apply(node('b', 2.0).into());
    settle(&mut all);
    let nodes = |it: &Machine| it.document().list("test.node", &Fields::new()).unwrap();
    assert!(nodes(&all[1]).is_empty());
    assert_eq!(all[1].status().waiting, [("test.node".into(), 2)]);
    assert_eq!(all[1].trouble(), None);
    // Everything else arrived, and changes to them wait together with them.
    assert_eq!(content(all[1].document()).0.len(), 8);
    let of_a = nodes(&all[0])[0].id.clone();
    let fields = [("x".into(), Some(Value::Number(5.0)))].into();
    all[0].apply(vec![Operation::Update { id: of_a, fields }]);
    settle(&mut all);
    assert_eq!(all[1].waiting().len(), 2);

    // One that comes when only the second is there gets them from it, and declares what it doesn't
    // know from the file.
    all[1].storage().send_everything();
    all[1].round();
    let third = Machine::new();
    copy(&all[1], &third);
    all.push(third);
    assert_eq!(all[2].link(None), Ok(None));
    all[2].round();
    assert_eq!(nodes(&all[2]), nodes(&all[0]));
    assert_eq!(all[2].document().record_type("test.node"), Ok(&newer()));

    // The declaration arrives, and goes again before they are taken in.
    all[1]
        .storage()
        .declare("test.node".into(), newer())
        .unwrap();
    all[1].wait(MINUTE);
    assert!(all[1].status().arrived);
    all[1]
        .storage()
        .declare("test.node".into(), node_type())
        .unwrap();
    all[1].round();
    assert_eq!(all[1].waiting().len(), 2);

    // They come in with the new version, together with what was written here in the meantime.
    all[1].apply(vec![rename(id('c'), "meantime")]);
    all[1].reopen();
    all[1]
        .storage()
        .declare("test.node".into(), newer())
        .unwrap();
    settle(&mut all);
    assert!(all[1].waiting().is_empty() && all[1].status().waiting.is_empty());
    assert_eq!(nodes(&all[1]).len(), 2);
    same(&all);
}

#[test]
fn a_clock_far_ahead_costs_nothing_once_it_is_right() {
    const YEARS: i64 = 3 * MOST_AHEAD;
    let mut all = pair();
    all[1].apply(vec![rename(id('b'), "right")]);
    let before = content(all[1].document()).0.len();
    all[0].clock.fetch_add(YEARS, Ordering::Relaxed);
    all[0].apply(vec![
        rename(id('a'), "ahead"),
        rename(id('b'), "ahead"),
        Operation::Delete { id: id('c') },
    ]);
    settle(&mut all);
    // It doesn't know, and the other refuses it, going on by itself.
    assert_eq!(all[0].trouble(), None);
    assert!(matches!(all[1].delay(), Some(Delay::Clock(date)) if date > NOW + YEARS));
    assert_eq!(content(all[1].document()).0.len(), before);
    assert_eq!(name(&all[0], 'b').as_deref(), Some("ahead"));

    all[0].clock.fetch_sub(YEARS, Ordering::Relaxed);
    all[0].apply(vec![rename(id('d'), "still ahead")]);
    let files = all[0].files();
    all[0].round();
    assert_eq!(all[0].trouble(), Some(Trouble::ClockAhead));
    assert_eq!(all[0].files(), files);
    let shown = content(all[0].document());
    assert_eq!(all[0].write_again(), Ok(()));
    assert_eq!(content(all[0].document()), shown);
    settle(&mut all);
    assert_eq!((all[0].trouble(), all[1].delay()), (None, None));
    assert_eq!(content(all[0].document()), shown);
    same(&all);
    let latest = all[1].document().seen().values().max().unwrap();
    assert!(*latest < NOW + MOST_AHEAD);

    // The clock that was wrong is that of the one that reads: it corrects itself.
    all[1].clock.fetch_sub(YEARS, Ordering::Relaxed);
    all[0].apply(vec![rename(id('a'), "fine")]);
    settle(&mut all);
    assert!(matches!(all[1].delay(), Some(Delay::Clock(_))));
    all[1].clock.fetch_add(YEARS, Ordering::Relaxed);
    settle(&mut all);
    assert_eq!(name(&all[1], 'a').as_deref(), Some("fine"));
}

#[test]
fn two_clocks_far_ahead_both_write_again() {
    let mut all = pair();
    for (machine, of) in all.iter_mut().zip(['a', 'b']) {
        machine.clock.fetch_add(3 * MOST_AHEAD, Ordering::Relaxed);
        let fields = [("note".into(), Some(text(&of.to_string())))].into();
        let note = Operation::Update {
            id: id('c'),
            fields,
        };
        machine.apply(vec![rename(id(of), "ahead"), note]);
    }
    settle(&mut all);
    all[1].apply(vec![Operation::Delete { id: id('d') }]);
    for machine in &mut all {
        machine.clock.store(NOW + 60 * MINUTE, Ordering::Relaxed);
        assert_eq!(machine.write_again(), Ok(()));
    }
    settle(&mut all);
    same(&all);
    for machine in &all {
        assert_eq!((machine.trouble(), machine.delay()), (None, None));
        assert_eq!(name(machine, 'a').as_deref(), Some("ahead"));
        assert_eq!(name(machine, 'b').as_deref(), Some("ahead"));
        assert_eq!(name(machine, 'd'), None);
        let note = machine
            .document()
            .get(&id('c'))
            .unwrap()
            .text("note")
            .unwrap()
            .to_owned();
        assert!(note.contains('a') && note.contains('b'), "{note}");
    }
    // Without anything ahead there is nothing to do.
    let computer = all[0].document().computer().clone();
    assert_eq!(all[0].write_again(), Ok(()));
    assert_eq!(*all[0].document().computer(), computer);
}

#[test]
fn what_waits_is_written_again_too() {
    for author_is_gone in [false, true] {
        let mut all = sharing(3);
        let newer = || RecordType {
            version: 4,
            ..node_type()
        };
        for machine in [0, 2] {
            let storage = all[machine].storage();
            storage.declare("test.node".into(), newer()).unwrap();
        }
        for machine in &mut all[..2] {
            machine.clock.fetch_add(3 * MOST_AHEAD, Ordering::Relaxed);
        }
        all[0].apply(node('a', 1.0).into());
        settle(&mut all);
        assert_eq!(all[1].waiting().len(), 1);
        if author_is_gone {
            let gone = all.remove(0);
            for machine in &all {
                fs::remove_dir_all(machine.folder_of(&gone)).unwrap();
            }
        }
        for machine in &mut all {
            if machine.clock.load(Ordering::Relaxed) > NOW + MOST_AHEAD {
                machine.clock.store(NOW + 60 * MINUTE, Ordering::Relaxed);
                assert_eq!(machine.write_again(), Ok(()));
            }
        }
        settle(&mut all);
        let nodes = |it: &Machine| it.document().list("test.node", &Fields::new()).unwrap();
        for machine in &all {
            assert_eq!(machine.trouble(), None);
            let computers = machine.status().computers;
            assert!(
                computers.iter().all(|it| it.delay.is_none()),
                "{computers:?}"
            );
        }
        assert_eq!(nodes(all.last().unwrap()).len(), 1);
        for machine in &mut all {
            let storage = machine.storage();
            storage.declare("test.node".into(), newer()).unwrap();
        }
        settle(&mut all);
        assert!(all.iter_mut().all(|it| it.waiting().is_empty()));
        assert_eq!(nodes(&all[0]).len(), 1);
        same(&all);
    }
}

#[test]
fn a_computer_says_what_it_waits_for() {
    let mut all = pair();
    for at in 0..3 {
        all[0].apply(vec![rename(id('a'), &at.to_string())]);
        all[0].wait(MINUTE);
    }
    let numbers = all[0].files();
    let [.., first, second, third] = &numbers[..] else {
        panic!("{numbers:?}")
    };
    copy(&all[0], &all[1]);
    let folder = all[1].folder_of(&all[0]);
    let text = fs::read_to_string(folder.join(first)).unwrap();
    fs::remove_file(folder.join(second)).unwrap();
    all[1].round();
    // What is in order was read, and what comes after waits.
    assert_eq!(name(&all[1], 'a').as_deref(), Some("0"));
    assert_eq!(all[1].delay(), Some(Delay::Waiting));
    let link = &all[1].status().computers[0];
    assert_eq!((&*link.name, link.last.is_some()), ("Studio", true));

    // Another file with its name, one that ends early, and one of a newer Nesso.
    let whole = fs::read_to_string(all[0].own_folder().join(second)).unwrap();
    let mut with = |text: &str| {
        fs::write(folder.join(second), text).unwrap();
        all[1].round();
        assert_eq!(name(&all[1], 'a').as_deref(), Some("0"));
        assert_eq!(all[1].trouble(), None);
        all[1].delay().unwrap()
    };
    assert!(matches!(with(&text), Delay::Damaged { .. }));
    let more = whole.replace("\"seen\":{", "\"seen\":{\"0123456789ab\":5,");
    assert!(matches!(with(&more), Delay::Damaged { .. }));
    assert_eq!(with(&whole[..whole.len() - 9]), Delay::Waiting);
    let newer = whole.replace("\"format\":1", "\"new\":[],\"format\":2");
    assert_eq!(with(&newer), Delay::NewerNesso);
    let Delay::Damaged { file, reason } = with(&whole.replace("\"mark\"", "\"other\"")) else {
        panic!()
    };
    assert_eq!(
        (file, &*reason),
        (
            second[..second.len() - 5].parse().unwrap(),
            "mark is missing"
        )
    );

    // This one goes on writing, and a full file puts everything in order.
    all[1].apply(vec![rename(id('b'), "goes on")]);
    all[1].round();
    copy(&all[1], &all[0]);
    all[0].storage().send_everything();
    all[0].round();
    let sent = all[0].files().last().unwrap().clone();
    fs::copy(all[0].own_folder().join(&sent), folder.join(&sent)).unwrap();
    all[1].round();
    assert_eq!(all[1].delay(), None);
    assert!(folder.join(third).exists());
    assert_eq!(name(&all[1], 'a').as_deref(), Some("2"));
    assert_eq!(name(&all[0], 'b').as_deref(), Some("goes on"));
}

#[test]
fn a_folder_that_is_not_there_is_never_made() {
    let mut one = Machine::linked();
    one.round();
    let away = one.data.0.join("away");
    fs::rename(&one.shared.0, &away).unwrap();
    one.apply(vec![concept(id('a'), "meanwhile")]);
    one.round();
    assert_eq!(one.trouble(), Some(Trouble::FolderMissing));
    assert!(one.status().sending && !one.shared.0.exists());
    fs::rename(&away, &one.shared.0).unwrap();
    one.round();
    assert_eq!((one.trouble(), one.files().len()), (None, 2));
}

#[test]
fn the_thread_writes_reads_and_ends() {
    let shared = Folder::new();
    let start = |folder: &Folder| {
        let mut storage = folder.open().unwrap();
        let (told, heard) = channel();
        storage.watch(move |status| drop(told.send(status.clone())));
        // Without a folder the thread has nothing to do.
        assert_eq!(heard.recv_timeout(SOON).unwrap().folder, PathBuf::new());
        assert_eq!(storage.link(&shared.0, None), Ok(None));
        (storage, heard)
    };
    let until = |heard: &Receiver<Status>, done: &dyn Fn(&Status) -> bool| {
        while !done(&heard.recv_timeout(SOON).unwrap()) {}
    };
    let (one, two) = (Folder::new(), Folder::new());
    let (mut first, heard) = start(&one);
    until(&heard, &|it| !it.sending);
    // Too soon to be sent, but closing does.
    apply(&mut first, vec![concept(id('a'), "last")]).unwrap();
    first.close_well();
    assert!(
        heard.iter().all(|it| it.trouble.is_none()),
        "the thread ended"
    );

    let (mut second, heard) = start(&two);
    while second.document().get(&id('a')).is_none() {
        until(&heard, &|it| it.arrived);
        while second.receive().is_some() {}
    }
    assert_eq!(
        second.document().get(&id('a')).unwrap().text("name"),
        Some("last")
    );
    second.unlink().unwrap();
    until(&heard, &|it| it.folder.as_os_str().is_empty());
    second.close_well();
}

fn numbered(at: usize) -> Id {
    format!("{at:08}-0000-4000-8000-000000000000").into()
}

fn memberships(machine: &Machine) -> usize {
    let all = machine.document().list("membership", &Fields::new());
    all.unwrap().len()
}

fn member() -> Operation {
    let of = [("project", 'f'), ("concept", '9')];
    create(
        "membership",
        format!("membership:{}:{}", id('f'), id('9')).into(),
        fields(of.map(|(name, it)| (name, Value::Ref(id(it))))),
    )
}

/// The second one has half of a file: a concept, and not yet what hangs from it.
fn half_arrived(before: impl FnOnce(&mut Machine)) -> [Machine; 2] {
    let mut all = pair();
    all[0].apply(vec![concept(id('9'), "first"), member()]);
    // The concept is later than what hangs from it, so it doesn't tell that this wasn't there.
    all[0].apply(vec![rename(id('9'), "later")]);
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].part = 1;
    all[1].reopen();
    before(&mut all[1]);
    all[1].wait(MINUTE);
    assert!(all[1].receive());
    assert_eq!(name(&all[1], '9').as_deref(), Some("later"));
    assert_eq!(memberships(&all[1]), 0);
    all
}

#[test]
fn a_change_sees_a_whole_file_or_nothing_of_it() {
    for writing in [true, false] {
        let mut all = half_arrived(|_| {});
        // Someone who is writing goes on with what they see.
        let visit = writing.then(Visit::default);
        let caller = Caller { visit, ..person() };
        let params = json!({ "id": *id('a'), "name": "mine" });
        let storage = all[1].storage();
        storage.run("concept.update", params, &caller).unwrap();
        assert_eq!(memberships(&all[1]), usize::from(!writing));
    }

    let mut all = half_arrived(|_| {});
    all[1].apply(vec![Operation::Delete { id: id('9') }]);
    settle(&mut all);
    same(&all);
    assert_eq!(name(&all[1], '9'), None);

    // Also after closing or stopping halfway, when what hangs from it is later.
    for close in [true, false] {
        let mut all = pair();
        all[0].apply(vec![concept(id('9'), "first")]);
        all[0].apply(vec![member()]);
        all[0].wait(MINUTE);
        copy(&all[0], &all[1]);
        all[1].part = 1;
        all[1].reopen();
        all[1].wait(MINUTE);
        assert!(all[1].receive());
        assert_eq!(
            (name(&all[1], '9').is_some(), memberships(&all[1])),
            (true, 0)
        );
        if close {
            all[1].reopen();
            all[1].apply(vec![Operation::Delete { id: id('9') }]);
        } else {
            all[1].storage().unlink().unwrap();
            all[1].apply(vec![Operation::Delete { id: id('9') }]);
            assert_eq!(all[1].link(None), Ok(None));
        }
        settle(&mut all);
        same(&all);
        assert_eq!(name(&all[1], '9'), None);
    }

    // Going back and forth can delete too.
    let mut all = half_arrived(|it| it.apply(vec![concept(id('8'), "mine")]));
    all[1].storage().undo().unwrap();
    assert_eq!((name(&all[1], '8'), memberships(&all[1])), (None, 1));
    let mut all = half_arrived(|it| {
        it.apply(vec![Operation::Delete { id: id('a') }]);
        it.storage().undo().unwrap();
    });
    all[1].storage().redo().unwrap();
    assert_eq!((name(&all[1], 'a'), memberships(&all[1])), (None, 1));
}

#[test]
fn a_type_is_not_declared_anew_halfway() {
    let mut all = pair();
    let needs = |version, target: &str| {
        let kind = FieldKind::Ref(target.into());
        let field = Field {
            kind,
            required: true,
        };
        RecordType {
            version,
            fields: [("of".into(), field)].into(),
            key: Vec::new(),
        }
    };
    for machine in &mut all {
        let storage = machine.storage();
        storage
            .declare("test.b".into(), needs(1, "concept"))
            .unwrap();
        storage
            .declare("test.a".into(), needs(1, "test.b"))
            .unwrap();
    }
    let of = |target| fields([("of", Value::Ref(id(target)))]);
    all[0].apply(vec![
        create("test.b", id('8'), of('a')),
        create("test.a", id('9'), of('8')),
    ]);
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].part = 1;
    all[1].reopen();
    all[1].wait(MINUTE);
    assert!(all[1].receive());
    // Here, but hidden until what it needs comes.
    assert!(all[1].document().marked().contains_key(&id('9')));
    assert!(all[1].document().get(&id('9')).is_none());
    let anew = all[1]
        .storage()
        .declare("test.a".into(), needs(2, "test.b"));
    assert_eq!(
        anew.unwrap_err().code,
        nesso_core::ErrorCode::RecordTypeInUse
    );
    settle(&mut all);
    assert!(all.iter().all(|it| it.document().get(&id('9')).is_some()));
}

#[test]
fn history_does_not_report_steps_invalidated_by_an_arrival() {
    for redo in [false, true] {
        let mut all = pair();
        all[1].part = 1;
        all[1].reopen();
        all[1].apply(vec![rename(id('a'), "local")]);
        let command = if redo {
            all[1].storage().undo().unwrap();
            "history.redo"
        } else {
            "history.undo"
        };
        all[0].wait(MINUTE);
        all[0].apply(vec![rename(id('a'), "remote"), rename(id('b'), "first")]);
        all[0].wait(MINUTE);
        copy(&all[0], &all[1]);
        all[1].wait(MINUTE);
        assert!(all[1].receive());
        assert_eq!(name(&all[1], 'b').as_deref(), Some("first"));
        let document = all[1].document();
        let step = if redo {
            document.next_redo()
        } else {
            document.next_undo()
        };
        assert!(step.is_some());

        let answer = all[1].storage().run(command, json!({}), &person()).unwrap();

        assert_eq!(name(&all[1], 'a').as_deref(), Some("remote"));
        assert_eq!(answer, Json::Null);
    }
}

#[test]
fn a_plugin_refused_after_an_arrival_leaves_its_declarations_unchanged() {
    use crate::{Plugins, Sources};
    use rune_psychoscript::ScriptOptions;

    let mut all = pair();
    let empty = RecordType {
        version: 1,
        fields: BTreeMap::new(),
        key: Vec::new(),
    };
    for machine in &mut all {
        let storage = machine.storage();
        storage.declare("test.empty".into(), empty.clone()).unwrap();
        storage.declare("test.z".into(), empty.clone()).unwrap();
    }
    all[0].apply(vec![
        concept(id('9'), "first"),
        create("test.z", id('8'), Fields::new()),
    ]);
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].part = 1;
    all[1].reopen();
    all[1].wait(MINUTE);
    assert!(all[1].receive());
    assert_eq!(name(&all[1], '9').as_deref(), Some("first"));
    assert!(all[1].document().get(&id('8')).is_none());

    let package = r#"{"name":"nesso-plugin-test","nesso":{
        "id":"test","api":"0.1","label":"Test",
        "types":{"empty":{"version":2},"z":{"version":2}}
    }}"#;
    let files = Sources::single("module.exports = {};").with("package.json", package);
    let mut plugins = Plugins::new(ScriptOptions::new(), |_, _, _, _| {}, "en", || NOW);
    let storage = all[1].storage();
    let error = plugins.enable(files, storage).unwrap_err();
    assert_eq!(
        error.code,
        ErrorCode::Core(nesso_core::ErrorCode::RecordTypeInUse)
    );
    assert_eq!(storage.document().record_type("test.empty"), Ok(&empty));
}

#[test]
fn what_came_back_while_changing_is_told_by_the_next_part() {
    let mut all = pair();
    all[1].part = 1;
    all[1].reopen();
    all[1].apply(vec![Operation::Delete { id: id('a') }]);
    let one = all[0].document().computer().clone();
    all[0].apply("abc".chars().map(|at| rename(id(at), "one")).collect());
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].wait(MINUTE);
    assert_eq!(all[1].storage().receive(), Some(Vec::new()));
    all[1].apply(vec![rename(id('e'), "two")]);
    assert_eq!(name(&all[1], 'a').as_deref(), Some("one"));
    assert_eq!(all[1].storage().receive(), Some(vec![(id('a'), one)]));
    assert_eq!(all[1].storage().receive(), None);
}

#[test]
fn long_notes_written_on_both_sides_arrive_a_few_at_a_time() {
    let mut all = pair();
    let ids: Vec<Id> = (0..20).map(numbered).collect();
    let made = ids.iter().map(|id| concept(id.clone(), "long"));
    all[0].apply(made.collect());
    settle(&mut all);
    for (machine, line) in all.iter_mut().zip(["one\n", "two\n"]) {
        let note = Some(text(&line.repeat(900)));
        let notes = ids.iter().map(|id| Operation::Update {
            id: id.clone(),
            fields: [("note".into(), note.clone())].into(),
        });
        machine.apply(notes.collect());
    }
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].wait(MINUTE);
    let mut parts = 0;
    while all[1].receive() {
        parts += 1;
    }
    assert!((5..10).contains(&parts), "{parts}");
}

#[test]
fn what_was_deleted_before_it_was_sent_stays_so_under_another_name() {
    let mut all = pair();
    // Its last change before was sent, and nothing else is left of it.
    all[0].apply(vec![rename(id('a'), "sent")]);
    settle(&mut all);
    all[0].apply(vec![rename(id('a'), "not sent")]);
    all[0].apply(vec![Operation::Delete { id: id('a') }]);
    fs::remove_dir_all(all[0].own_folder()).unwrap();
    settle(&mut all);
    same(&all);
    assert_eq!(name(&all[0], 'a'), None);
}

/// Another folder, with what someone else wrote there.
fn another_folder() -> Folder {
    let mut other = alone("other");
    other.link(None).unwrap();
    other.round();
    std::mem::replace(&mut other.shared, Folder::new())
}

#[test]
fn what_waits_is_neither_nothing_nor_left_out_of_the_backup() {
    let mut all = pair();
    let empty = |version| RecordType {
        version,
        fields: BTreeMap::new(),
        key: Vec::new(),
    };
    all[0]
        .storage()
        .declare("test.alone".into(), empty(1))
        .unwrap();
    // Only what waits is left on the second one.
    all[1] = Machine::new();
    all[1]
        .storage()
        .declare("test.alone".into(), empty(2))
        .unwrap();
    all[0].apply(
        "abcdef"
            .chars()
            .map(|at| Operation::Delete { id: id(at) })
            .collect(),
    );
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    assert_eq!(all[1].link(None), Ok(None));
    all[1].round();
    let keep = |machine: &mut Machine| {
        let (answer, kept) = channel();
        machine.storage().send(Message::Keep(answer));
        kept.recv().unwrap().unwrap();
        backups(&machine.data.0).unwrap()
    };
    let before = keep(&mut all[1]).len();
    all[0].apply(vec![create("test.alone", id('7'), Fields::new())]);
    all[0].wait(MINUTE);
    copy(&all[0], &all[1]);
    all[1].round();
    assert_eq!(all[1].waiting().len(), 1);
    assert!(content(all[1].document()).0.is_empty());

    all[1].shared = another_folder();
    assert_eq!(all[1].link(None), Ok(Some(vec!["Studio".into()])));
    assert_eq!(all[1].waiting().len(), 1);
    assert_eq!(all[1].link(Some(Choice::UseFolder)), Ok(None));
    assert!(all[1].waiting().is_empty());
    let kept = backups(&all[1].data.0).unwrap();
    assert_eq!(kept.len(), before + 1);
    let kept = rusqlite::Connection::open(&kept[0].path).unwrap();
    let count = "SELECT count(*) FROM waiting";
    assert_eq!(kept.query_row(count, [], |row| row.get(0)), Ok(1));
}

#[test]
fn what_could_be_saved_only_later_is_sent_then() {
    let mut all = pair();
    let long = "long ".repeat(20_000);
    all[0].storage().limit(1);
    all[0].apply(vec![rename(id('a'), &long)]);
    all[0].wait(MINUTE);
    assert!(
        matches!(all[0].trouble(), Some(Trouble::Failed(error)) if error.code == ErrorCode::Disk)
    );
    assert!(all[0].status().sending);
    all[0].storage().limit(1_000_000);
    settle(&mut all);
    assert_eq!(all[0].trouble(), None);
    assert_eq!(name(&all[1], 'a').as_deref(), Some(&*long));
}

#[test]
fn a_full_send_is_tried_again_after_a_failed_save() {
    let mut machine = Machine::linked();
    machine.wait(0);
    sql(
        &mut machine,
        "CREATE TRIGGER stop BEFORE INSERT ON records
         BEGIN SELECT RAISE(FAIL, 'cannot save records'); END;",
    );
    machine.apply(vec![concept(id('a'), "unsaved")]);
    machine.storage().send_everything();
    machine.wait(0);
    assert!(matches!(machine.trouble(), Some(Trouble::Failed(_))));
    assert_eq!(machine.files(), ["1.full.json"]);
    sql(&mut machine, "DROP TRIGGER stop");
    machine.wait(QUIET);
    assert_eq!(machine.files(), ["1.full.json", "2.full.json"]);
}

#[test]
fn the_document_and_its_folder_change_together() {
    let mut machine = alone("mine");
    machine.link(None).unwrap();
    machine.round();
    let on_disk = |machine: &mut Machine| -> (String, String) {
        machine.storage().run_on_writer(|db| {
            let query = "SELECT id, folder FROM document, link";
            db.query_row(query, [], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
        })
    };
    let before = on_disk(&mut machine);
    let _old = std::mem::replace(&mut machine.shared, another_folder());
    // It stops before the folder.
    sql(
        &mut machine,
        "CREATE TRIGGER stop BEFORE UPDATE OF folder ON link
         BEGIN SELECT RAISE(ABORT, 'stopped'); END",
    );
    assert_eq!(machine.link(Some(Choice::UseFolder)), Err(ErrorCode::Disk));
    assert_eq!(on_disk(&mut machine), before);
    sql(&mut machine, "DROP TRIGGER stop");
    machine.reopen();
    let after = on_disk(&mut machine);
    assert!(after.0 != before.0 && after.1 != before.1);
    machine.round();
    assert_eq!(machine.trouble(), None);
    assert!(content(machine.document()).0[0].text("name") == Some("other"));
}
