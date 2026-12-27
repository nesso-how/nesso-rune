use super::{super::tests, *};
use crate::storage::backup::{backup_folder, choose_backup_folder};
use std::path::Path;

/// A document that holds this concept, with a backup of it.
fn with_backups(name: &str) -> Folder {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
    apply(&mut storage, vec![concept(id('a'), name)]).unwrap();
    storage.close_well();
    fs::remove_dir_all(folder.0.join("backups")).unwrap();
    folder.open().unwrap().close_well();
    folder
}

fn open_on(folder: &Folder, day: i64) -> Storage {
    Storage::open(&folder.0, move || NOW + day * DAY, |_| {}).unwrap()
}

/// Opens the document on this day and renames its concept.
fn change(folder: &Folder, day: i64, name: &str) {
    let mut storage = open_on(folder, day);
    apply(&mut storage, vec![rename(id('a'), name)]).unwrap();
    storage.settle();
    storage.close_well();
}

fn choose(folder: &Folder, chosen: &Path) {
    choose_backup_folder(&folder.0, chosen).unwrap();
}

fn content(folder: &Folder) -> Vec<String> {
    let storage = folder.open().unwrap();
    let names = names(storage.document());
    storage.close_well();
    names
}

/// What each backup holds, latest first.
fn kept(folder: &Folder) -> Vec<Vec<String>> {
    let backups = backups(&folder.0).unwrap().into_iter();
    backups.map(|backup| read(&backup.path)).collect()
}

fn read(path: &Path) -> Vec<String> {
    let db = database::connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    names(&database::read(&db).unwrap())
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn documents_that_share_a_folder_never_touch_the_backups_of_another() {
    let disk = Folder::new();
    let [one, other] = ["one", "other"].map(with_backups);
    for folder in [&one, &other] {
        let storage = folder.open().unwrap();
        let chosen = storage.choose_backup_folder(disk.0.clone());
        chosen.recv().unwrap().unwrap();
        assert_eq!(backup_folder(&folder.0), Ok(disk.0.clone()));
        // At once, and also if the other has today's.
        assert_eq!(backups(&folder.0).unwrap().len(), 1);
        storage.close_well();
    }
    assert_eq!(kept(&one), [["one"]]);
    assert_eq!(kept(&other), [["other"]]);
    for day in 1..10 {
        change(&one, day, &format!("one, day {day}"));
    }
    assert_eq!(kept(&one).len(), 7);
    assert_eq!(kept(&other), [["other"]]);
    // Those from before stay where they were.
    assert_eq!(fs::read_dir(one.0.join("backups")).unwrap().count(), 1);
}

#[test]
fn choosing_a_folder_makes_one_in_it_only_if_there_is_none() {
    let (folder, disk, other) = (with_backups("saved"), Folder::new(), Folder::new());
    choose(&folder, &disk.0);
    change(&folder, 0, "changed");
    let there = backups(&folder.0).unwrap();
    assert_eq!(there.len(), 1);
    let place = there[0].path.parent().unwrap();
    // The one in use, in each way a person can point at it.
    let link = other.0.join("link");
    link_dir(place, &link);
    for same in [&disk.0, place, &link] {
        choose(&folder, same);
        assert_eq!(backup_folder(&folder.0), Ok(disk.0.clone()));
        assert_eq!(backups(&folder.0).unwrap(), there);
    }
    let gone = disk.0.join("gone");
    choose_backup_folder(&folder.0, &gone).unwrap_err();
    assert_eq!(backup_folder(&folder.0), Ok(disk.0.clone()));
    assert!(!gone.exists());

    // Another and back, with the same name.
    choose(&folder, &other.0);
    assert!(backups(&folder.0).unwrap().is_empty());
    assert!(other.0.join(place.file_name().unwrap()).is_dir());
    choose(&folder, &disk.0);
    assert_eq!(backups(&folder.0).unwrap(), there);

    // After the default one, a new one.
    for default in [folder.0.clone(), folder.0.join("backups")] {
        choose(&folder, &default);
        assert_eq!(backup_folder(&folder.0), Ok(folder.0.join("backups")));
        choose(&folder, &disk.0);
        assert!(backups(&folder.0).unwrap().is_empty());
    }
    assert!(there[0].path.exists());
}

#[test]
fn without_the_chosen_folder_saving_goes_on_and_nothing_is_written_elsewhere() {
    let (folder, disk) = (with_backups("saved"), Folder::new());
    choose(&folder, &disk.0);
    folder.open().unwrap().close_well();
    let place = backups(&folder.0).unwrap()[0].path.clone();
    let place = place.parent().unwrap();
    assert_eq!(place.parent(), Some(&*disk.0));

    let away = Folder::new();
    // The whole disk, or only what is on it, as when its mount point stays there empty.
    for (from, to) in [
        (&*disk.0, away.0.join("disk")),
        (place, away.0.join("place")),
    ] {
        fs::rename(from, &to).unwrap();
        let (mut storage, heard) = folder.open_and_listen();
        let problem = heard.recv_timeout(SOON).unwrap().backup.unwrap();
        assert_eq!(problem.code, ErrorCode::NoBackupFolder);
        assert_eq!(problem.reason.as_deref(), disk.0.to_str());
        apply(&mut storage, vec![rename(id('a'), "still saved")]).unwrap();
        storage.finish().unwrap();
        assert_eq!(backups(&folder.0).unwrap_err().code, problem.code);
        assert!(!from.exists());
        assert_eq!(fs::read_dir(folder.0.join("backups")).unwrap().count(), 1);

        fs::rename(&to, from).unwrap();
        storage.retry();
        assert_eq!(heard.recv_timeout(SOON).unwrap(), Problems::default());
        storage.close_well();
    }
}

#[test]
fn a_document_that_does_not_open_finds_its_backups_in_the_chosen_folder() {
    let (folder, disk) = (with_backups("before"), Folder::new());
    choose(&folder, &disk.0);
    change(&folder, 1, "chosen");
    change(&folder, 2, "late");
    let there = backups(&folder.0).unwrap();
    fs::write(folder.database(), "damaged").unwrap();
    let recover = || {
        let error = folder.open().err().unwrap();
        recovery(&folder.0, &error).unwrap().unwrap()
    };
    assert_eq!(recover().backup.as_ref(), Some(&there[0]));
    assert_eq!(recover().unseen, None);

    let away = Folder::new();
    let away = away.0.join("disk");
    fs::rename(&disk.0, &away).unwrap();
    let recovery = recover();
    assert_eq!(recovery.unseen.unwrap().code, ErrorCode::NoBackupFolder);
    assert_eq!(read(&recovery.backup.unwrap().path), ["before"]);
    // There can be some there.
    fs::remove_dir_all(folder.0.join("backups")).unwrap();
    fs::remove_file(folder.database()).unwrap();
    assert_eq!(folder.refused(), ErrorCode::Missing);

    let settings = folder.0.join("settings.json");
    let chosen = fs::read(&settings).unwrap();
    fs::write(&settings, "{").unwrap();
    fs::write(folder.database(), "damaged").unwrap();
    start_from_empty(&folder.0, NOW).unwrap_err();
    assert_eq!(fs::read(folder.database()).unwrap(), b"damaged");
    fs::write(&settings, chosen).unwrap();
    // As a mount point that stays there empty: nothing is written in it.
    fs::create_dir(&disk.0).unwrap();
    start_from_empty(&folder.0, NOW).unwrap();
    assert!(content(&folder).is_empty());
    assert_eq!(backup_folder(&folder.0), Ok(folder.0.join("backups")));
    assert_eq!(fs::read_dir(&disk.0).unwrap().count(), 0);
}

#[test]
fn a_mistake_in_another_choice_stops_no_backup() {
    let (folder, disk, other) = (with_backups("before"), Folder::new(), Folder::new());
    choose(&folder, &disk.0);
    let settings = folder.0.join("settings.json");
    let mut wrong: serde_json::Value =
        serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    wrong["theme"] = true.into();
    fs::write(&settings, wrong.to_string()).unwrap();
    change(&folder, 1, "chosen");
    let there = backups(&folder.0).unwrap();
    assert!(there[0].path.starts_with(&disk.0));

    fs::write(folder.database(), "damaged").unwrap();
    let error = folder.open().err().unwrap();
    let found = recovery(&folder.0, &error).unwrap().unwrap();
    assert_eq!(found.backup.as_ref(), Some(&there[0]));
    assert_eq!(found.unseen, None);
    start_from_empty(&folder.0, NOW).unwrap();
    assert_eq!(backup_folder(&folder.0), Ok(disk.0.clone()));
    assert!(backups(&folder.0).unwrap().is_empty());
    for chosen in [folder.0.clone(), other.0.clone()] {
        choose(&folder, &chosen);
    }
    assert_eq!(backup_folder(&folder.0), Ok(other.0.clone()));
    let kept: serde_json::Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(kept["theme"], true);

    // One about the backups isn't overwritten.
    fs::write(&settings, r#"{ "backups": 7 }"#).unwrap();
    choose_backup_folder(&folder.0, &folder.0).unwrap_err();
    assert_eq!(fs::read(&settings).unwrap(), br#"{ "backups": 7 }"#);
}

#[test]
fn starting_from_empty_never_uses_the_backups_of_the_document_before() {
    let (folder, disk) = (with_backups("before"), Folder::new());
    choose(&folder, &disk.0);
    change(&folder, 1, "chosen");
    let there = backups(&folder.0).unwrap();
    fs::write(folder.database(), "damaged").unwrap();
    start_from_empty(&folder.0, NOW).unwrap();
    assert!(content(&folder).is_empty());
    assert_eq!(backup_folder(&folder.0), Ok(disk.0.clone()));
    assert!(!backups(&folder.0).unwrap().contains(&there[0]));
    assert_eq!(read(&there[0].path), ["before"]);

    // Where no folder can be made, the default one stays.
    #[cfg(unix)]
    {
        fs::write(folder.database(), "damaged").unwrap();
        set_mode(&disk.0, 0o500);
        let started = start_from_empty(&folder.0, NOW + DAY);
        set_mode(&disk.0, 0o700);
        started.unwrap();
        assert_eq!(backup_folder(&folder.0), Ok(folder.0.join("backups")));
    }
}

fn go_back(folder: &Folder, backup: &Path, now: i64) {
    let mut storage = Storage::open(&folder.0, move || now, |_| {}).unwrap();
    assert!(storage.go_back(backup).unwrap().is_empty());
    storage.close_well();
}

#[test]
fn going_back_keeps_the_present_document_and_every_backup() {
    let folder = with_backups("day 0");
    for day in 1..9 {
        change(&folder, day, &format!("day {day}"));
    }
    let before = backups(&folder.0).unwrap();
    assert_eq!(before.len(), 7);
    let oldest = &before[6];
    let expected = read(&oldest.path);
    // The same second as the latest, whose place it must not take.
    go_back(&folder, &oldest.path, before[0].date);
    let after = backups(&folder.0).unwrap();
    assert_eq!(after[1..], before);
    assert_eq!(read(&after[0].path), ["day 8"]);
    assert_eq!(content(&folder), expected);

    // And back again, and then to each of them.
    for backup in after.iter().chain(&before) {
        go_back(&folder, &backup.path, NOW + 8 * DAY);
        assert_eq!(content(&folder), read(&backup.path));
        let kept = backups(&folder.0).unwrap();
        assert!(after.iter().all(|backup| kept.contains(backup)));
    }
}

#[test]
fn going_back_keeps_the_present_document_also_if_the_clock_was_ahead() {
    let folder = with_backups("day 0");
    for day in 1..9 {
        change(&folder, day, &format!("day {day}"));
    }
    let oldest = backups(&folder.0).unwrap().remove(6);
    go_back(&folder, &oldest.path, NOW);
    assert_eq!(kept(&folder)[0], ["day 8"]);
}

#[test]
fn going_back_does_nothing_if_any_step_fails() {
    let (folder, disk) = (with_backups("old"), Folder::new());
    let old = backups(&folder.0).unwrap().remove(0).path;
    choose(&folder, &disk.0);
    change(&folder, 1, "present");
    let mut storage = open_on(&folder, 2);
    storage.settle();
    apply(&mut storage, vec![rename(id('a'), "later")]).unwrap();
    let place = backups(&folder.0).unwrap().remove(0).path;
    let place = place.parent().unwrap();
    let mut refused = |backup: &Path, code| {
        let error = storage.go_back(backup).unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(names(storage.document()), ["later"]);
    };

    let damaged = folder.0.join("backups/damaged");
    fs::write(&damaged, "nothing").unwrap();
    refused(&damaged, ErrorCode::UnusableBackup);
    refused(&folder.0.join("backups/gone"), ErrorCode::UnusableBackup);
    // The present one can't be saved.
    let blocked = place.join("nesso.part");
    fs::create_dir(&blocked).unwrap();
    refused(&old, ErrorCode::Disk);
    fs::remove_dir(&blocked).unwrap();
    let away = disk.0.join("away");
    fs::rename(place, &away).unwrap();
    refused(&old, ErrorCode::NoBackupFolder);
    fs::rename(&away, place).unwrap();

    storage.go_back(&old).unwrap();
    assert_eq!(names(storage.document()), ["old"]);
}

/// Concept a in project d, with a node there, and a copy of the document.
fn with_node(name: &str) -> (Folder, Storage, PathBuf) {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
    storage.declare("test.node".into(), node_type()).unwrap();
    let batch = vec![
        concept(id('a'), name),
        create("project", id('d'), fields([("name", text(""))])),
        create("membership", member(), fields(ends())),
        node(1.0),
    ];
    apply(&mut storage, batch).unwrap();
    let copy = copied(&folder, &storage, "copy.db");
    (folder, storage, copy)
}

fn copied(folder: &Folder, storage: &Storage, name: &str) -> PathBuf {
    let copy = folder.0.join("backups").join(name);
    storage.finish().unwrap();
    let to = copy.clone();
    storage.run_on_writer(move |db| database::copy(db, to.to_str().unwrap()).unwrap());
    copy
}

fn ends() -> [(&'static str, Value); 2] {
    [("project", id('d')), ("concept", id('a'))].map(|(name, id)| (name, Value::Ref(id)))
}

fn member() -> Id {
    format!("membership:{}:{}", id('d'), id('a')).into()
}

fn node(x: f64) -> Operation {
    let fields = fields([
        ("membership", Value::Ref(member())),
        ("x", Value::Number(x)),
    ]);
    create("test.node", node_id(), fields)
}

fn node_id() -> Id {
    format!("test.node:{}", member()).into()
}

#[test]
fn going_back_is_one_change_to_undo() {
    let (_folder, mut storage, copy) = with_node("old");
    let old = tests::content(storage.document());
    let batch = vec![
        // With all that is about it.
        Operation::Delete { id: id('d') },
        rename(id('a'), "new"),
        concept(id('b'), "since"),
    ];
    apply(&mut storage, batch).unwrap();
    let new = tests::content(storage.document());

    assert!(storage.go_back(&copy).unwrap().is_empty());
    assert_eq!(tests::content(storage.document()), old);
    let step = storage.document().next_undo().unwrap();
    assert_eq!(
        (&step.author, &*step.command),
        (&Author::Person, "backup.restore")
    );
    storage.undo().unwrap();
    assert_eq!(tests::content(storage.document()), new);
    storage.redo().unwrap();
    assert_eq!(tests::content(storage.document()), old);
}

fn newer() -> RecordType {
    RecordType {
        version: 4,
        ..node_type()
    }
}

#[test]
fn going_back_leaves_what_has_another_form_also_if_the_backup_has_none() {
    let (folder, mut storage, _) = with_node("old");
    apply(&mut storage, vec![Operation::Delete { id: node_id() }]).unwrap();
    let copy = copied(&folder, &storage, "none.db");
    storage.declare("test.node".into(), newer()).unwrap();
    // Nobody has any, so there is nothing to say.
    assert!(storage.go_back(&copy).unwrap().is_empty());

    // Another is on a concept that the backup doesn't have, and goes with it.
    let membership: Id = format!("membership:{}:{}", id('d'), id('b')).into();
    let since: Id = format!("test.node:{membership}").into();
    let ends = [("project", id('d')), ("concept", id('b'))];
    let of_node = [
        ("membership", Value::Ref(membership.clone())),
        ("x", Value::Number(2.0)),
    ];
    let batch = vec![
        node(9.0),
        concept(id('b'), "since"),
        create(
            "membership",
            membership,
            fields(ends.map(|(name, id)| (name, Value::Ref(id)))),
        ),
        create("test.node", since.clone(), fields(of_node)),
    ];
    apply(&mut storage, batch).unwrap();
    let before = tests::content(storage.document());
    let stay = storage.go_back(&copy).unwrap();
    assert_eq!(stay, ["test.node".into()].into());
    let document = storage.document();
    assert_eq!(names(document), ["old"]);
    let there = document.get(&node_id()).unwrap();
    assert_eq!(there.fields["x"], Value::Number(9.0));
    assert_eq!(document.get(&since), None);
    storage.undo().unwrap();
    assert_eq!(tests::content(storage.document()), before);
}

#[test]
fn going_back_brings_back_what_only_another_form_kept() {
    let (folder, mut storage, _) = with_node("old");
    let mut other = Document::open("other".into(), [("test.node".into(), node_type())]).unwrap();
    let marked = storage.document().marked().clone();
    let seen = storage.document().seen().clone();
    other.merge(Some(NOW), &seen, marked).unwrap();
    let move_node = |mut it: Transaction| {
        let fields = [("x".into(), Some(Value::Number(2.0)))].into();
        let id = node_id();
        let result = it.apply(vec![Operation::Update { id, fields }], &Permissions::All);
        (it, result)
    };
    other
        .transaction(NOW, Author::Person, "test".into(), None, move_node)
        .unwrap();
    // The concept and the project are there again only for the node.
    let gone = ['a', 'd'].map(|at| Operation::Delete { id: id(at) });
    apply(&mut storage, gone.into()).unwrap();
    let document = storage.document_mut();
    let merged = document.merge(Some(NOW), other.seen(), other.marked().clone());
    storage.write(merged.unwrap().ids);
    assert_eq!(names(storage.document()), ["old"]);
    let copy = copied(&folder, &storage, "kept.db");

    let gone = ['a', 'd'].map(|at| Operation::Delete { id: id(at) });
    apply(&mut storage, gone.into()).unwrap();
    storage.declare("test.node".into(), newer()).unwrap();
    let stay = storage.go_back(&copy).unwrap();
    assert_eq!(stay, ["test.node".into()].into());
    assert_eq!(names(storage.document()), ["old"]);
    assert!(storage.document().get(&member()).is_some());
}

#[test]
fn going_back_is_checked_only_once_it_is_whole() {
    let (folder, mut storage, _) = with_node("old");
    let kind = |at, name| create("relation-type", id(at), fields([("name", text(name))]));
    let relation = |at| {
        let ends = [("source", id('a')), ("target", id('b'))];
        let ends = ends.map(|(name, id)| (name, Value::Ref(id)));
        create("relation", id(at), fields(ends))
    };
    let of_type = |at, kind: Option<char>| Operation::Update {
        id: id(at),
        fields: [("type".into(), kind.map(|at| Value::Ref(id(at))))].into(),
    };
    let batch = vec![
        concept(id('b'), "other"),
        kind('7', "causes"),
        relation('1'),
        of_type('1', Some('7')),
        relation('2'),
    ];
    apply(&mut storage, batch).unwrap();
    let copy = copied(&folder, &storage, "two.db");
    let old = tests::content(storage.document());
    // Without these two types the relations would be identical, and one goes with this concept.
    let batch = vec![
        concept(id('c'), "since"),
        Operation::Update {
            id: id('1'),
            fields: [("target".into(), Some(Value::Ref(id('c'))))].into(),
        },
        kind('8', "follows"),
        kind('9', "explains"),
        of_type('1', Some('8')),
        of_type('2', Some('9')),
        Operation::Delete { id: id('7') },
    ];
    apply(&mut storage, batch).unwrap();
    let new = tests::content(storage.document());
    assert!(storage.go_back(&copy).unwrap().is_empty());
    assert_eq!(tests::content(storage.document()), old);
    storage.undo().unwrap();
    assert_eq!(tests::content(storage.document()), new);
}

#[test]
fn going_back_refuses_a_backup_with_an_id_that_another_type_has_now() {
    let (folder, mut storage, _) = with_node("old");
    let group = |at| create("project", id(at), fields([("name", text("group"))]));
    let other = Folder::new();
    let mut there = other.open().unwrap();
    let batch = ['b', 'c'].map(|at| concept(id(at), "concept"));
    apply(&mut there, batch.into()).unwrap();
    let copy = copied(&other, &there, "other.db");
    apply(&mut storage, ['b', 'c'].map(group).into()).unwrap();
    let kept = backups(&folder.0).unwrap();
    // Both there, then one, and then both deleted.
    for gone in [Some('b'), Some('c'), None] {
        let before = tests::content(storage.document());
        let error = storage.go_back(&copy).unwrap_err();
        assert_eq!(error.code, ErrorCode::UnusableBackup);
        assert!(error.message.contains("to a project"), "{}", error.message);
        assert_eq!(tests::content(storage.document()), before);
        assert_eq!(backups(&folder.0).unwrap(), kept);
        let gone = gone.into_iter().map(|at| Operation::Delete { id: id(at) });
        apply(&mut storage, gone.collect()).unwrap();
    }
}

#[test]
fn going_back_needs_no_id_of_what_stays() {
    let pin = |of: Option<char>| {
        let node = of.map(|at| ("node".into(), Value::Ref(id(at))));
        create("test.pin", id('3'), node.into_iter().collect())
    };
    let kind = |version| RecordType {
        version,
        fields: Default::default(),
        key: Vec::new(),
    };
    let of_pin = RecordType {
        fields: [(
            "node".into(),
            Field {
                kind: FieldKind::Ref("test.kind".into()),
                required: false,
            },
        )]
        .into(),
        ..kind(1)
    };
    let with = |version| {
        let folder = Folder::new();
        let mut storage = folder.open().unwrap();
        storage.declare("test.kind".into(), kind(version)).unwrap();
        storage.declare("test.pin".into(), of_pin.clone()).unwrap();
        (folder, storage)
    };
    let (other, mut there) = with(1);
    let batch = vec![create("test.kind", id('1'), fields([])), pin(Some('1'))];
    apply(&mut there, batch).unwrap();
    let copy = copied(&other, &there, "other.db");

    let (_folder, mut storage) = with(2);
    apply(&mut storage, vec![concept(id('1'), "since")]).unwrap();
    let stay = storage.go_back(&copy).unwrap();
    assert_eq!(stay, ["test.kind".into()].into());
    let document = storage.document();
    assert!(document.get(&id('1')).is_none());
    assert!(document.get(&id('3')).unwrap().fields.is_empty());
}

#[test]
fn going_back_leaves_what_has_another_form_now() {
    let (folder, mut storage, _) = with_node("old");
    // Two types that didn't change: only the first can't be without a node.
    let on_node = |required| RecordType {
        version: 1,
        fields: [(
            "node".into(),
            Field {
                kind: FieldKind::Ref("test.node".into()),
                required,
            },
        )]
        .into(),
        key: Vec::new(),
    };
    storage.declare("test.mark".into(), on_node(true)).unwrap();
    storage.declare("test.pin".into(), on_node(false)).unwrap();
    let on = |name, at| create(name, id(at), fields([("node", Value::Ref(node_id()))]));
    let batch = vec![on("test.mark", '1'), on("test.pin", '3')];
    apply(&mut storage, batch).unwrap();
    let copy = copied(&folder, &storage, "marks.db");
    let delete = || vec![Operation::Delete { id: node_id() }];
    apply(&mut storage, delete()).unwrap();
    storage.declare("test.node".into(), newer()).unwrap();
    let batch = vec![node(9.0), on("test.mark", '2'), rename(id('a'), "new")];
    apply(&mut storage, batch).unwrap();

    let stay = storage.go_back(&copy).unwrap();
    assert_eq!(stay, ["test.mark".into(), "test.node".into()].into());
    assert_eq!(names(storage.document()), ["old"]);
    let document = storage.document();
    assert_eq!(document.record_type("test.node"), Ok(&newer()));
    let there = document.get(&node_id()).unwrap();
    assert_eq!(there.fields["x"], Value::Number(9.0));
    assert!(document.get(&id('1')).is_none());
    assert!(document.get(&id('2')).is_some());
    let pin = |storage: &Storage| storage.document().get(&id('3')).unwrap().fields.clone();
    assert_eq!(pin(&storage), fields([("node", Value::Ref(node_id()))]));

    apply(&mut storage, delete()).unwrap();
    storage.go_back(&copy).unwrap();
    assert!(pin(&storage).is_empty());
}

#[test]
fn going_back_brings_back_the_types_of_the_backup_and_no_others() {
    let (_folder, storage, copy) = with_node("old");
    let empty = Folder::new();
    let mut other = empty.open().unwrap();
    other.settle();
    let before = backups(&empty.0).unwrap().remove(0).path;
    assert!(other.go_back(&copy).unwrap().is_empty());
    assert_eq!(
        tests::content(other.document()),
        tests::content(storage.document())
    );
    // To one from before the plugin.
    assert!(other.go_back(&before).unwrap().is_empty());
    assert!(tests::content(other.document()).0.is_empty());
    other.undo().unwrap();
    assert_eq!(
        tests::content(other.document()),
        tests::content(storage.document())
    );
}

#[test]
fn another_computer_goes_back_too_but_keeps_what_only_it_wrote() {
    let (_folder, mut storage, copy) = with_node("old");
    let batch = vec![
        Operation::Delete { id: id('d') },
        concept(id('b'), "both"),
        concept(id('c'), "both"),
    ];
    apply(&mut storage, batch).unwrap();
    let mut other = Document::open("other".into(), [("test.node".into(), node_type())]).unwrap();
    let send = |from: &Document, to: &mut Document| {
        to.merge(Some(NOW), from.seen(), from.marked().clone())
            .unwrap();
    };
    send(storage.document(), &mut other);
    let write = |mut it: Transaction| {
        let result = it.apply(vec![rename(id('c'), "elsewhere")], &Permissions::All);
        (it, result)
    };
    other
        .transaction(NOW, Author::Person, "test".into(), None, write)
        .unwrap();

    storage.go_back(&copy).unwrap();
    assert_eq!(names(storage.document()), ["old"]);
    send(storage.document(), &mut other);
    assert_eq!(names(&other), ["old", "elsewhere"]);
    assert!(other.get(&node_id()).is_some());
    send(&other, storage.document_mut());
    assert_eq!(tests::content(&other), tests::content(storage.document()));
}

#[test]
fn a_copy_anywhere_is_a_whole_document() {
    let (folder, elsewhere) = (with_backups("saved"), Folder::new());
    let mut storage = folder.open().unwrap();
    let to = elsewhere.database();
    fs::write(&to, "something else").unwrap();
    apply(&mut storage, vec![rename(id('a'), "just written")]).unwrap();
    storage.save_copy(to).recv().unwrap().unwrap();
    assert_eq!(content(&elsewhere), ["just written"]);
    storage.close_well();
}

#[cfg(windows)]
#[test]
fn a_copy_leaves_no_bytes_of_the_local_identity() {
    let (folder, elsewhere) = (with_backups("saved"), Folder::new());
    let storage = folder.open().unwrap();
    storage.settle();
    let path = folder.database().canonicalize().unwrap();
    let path = path.to_str().unwrap().as_bytes();
    let to = elsewhere.0.join("copy.db");
    storage.save_copy(to.clone()).recv().unwrap().unwrap();
    let bytes = fs::read(&to).unwrap();
    assert!(!bytes.windows(path.len()).any(|part| part == path));
    let db = database::connect(&to, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let identity: String = db
        .query_row("SELECT file FROM document", [], |row| row.get(0))
        .unwrap();
    assert!(identity.is_empty());
}

#[test]
fn a_copy_never_replaces_what_is_of_nesso_or_half_a_file() {
    let (folder, disk) = (with_backups("saved"), Folder::new());
    choose(&folder, &disk.0);
    let mut storage = folder.open().unwrap();
    storage.settle();
    let backup = backups(&folder.0).unwrap().remove(0).path;
    let copy = |to: PathBuf| storage.save_copy(to).recv().unwrap().map_err(|it| it.code);
    let link = disk.0.join("link");
    link_dir(&folder.0, &link);
    let before = folder.files();
    for own in [
        folder.database(),
        folder.0.join("settings.json"),
        folder.0.join("backups/new.db"),
        link.join("nesso.db"),
        backup,
    ] {
        assert_eq!(copy(own.clone()), Err(ErrorCode::OwnFile), "{own:?}");
    }
    assert_eq!(folder.files(), before);

    // What can't be replaced is found only at the last step, and leaves nothing behind.
    let taken = disk.0.join("taken");
    fs::create_dir(&taken).unwrap();
    fs::write(taken.join("file"), "before").unwrap();
    let there = fs::read_dir(&disk.0).unwrap().count();
    assert_eq!(copy(taken.clone()), Err(ErrorCode::Disk));
    assert_eq!(fs::read_dir(&disk.0).unwrap().count(), there);
    // Nothing can be copied in the middle of a transaction.
    storage.run_on_writer(|db| db.execute_batch("BEGIN").unwrap());
    assert_eq!(copy(taken.join("file")), Err(ErrorCode::Disk));
    assert_eq!(fs::read(taken.join("file")).unwrap(), b"before");
    storage.run_on_writer(|db| db.execute_batch("COMMIT").unwrap());

    // It would lack the last changes.
    storage.limit(0);
    apply(&mut storage, vec![rename(id('a'), &"x".repeat(100_000))]).unwrap();
    let copied = storage.save_copy(disk.0.join("copy.db")).recv().unwrap();
    assert_eq!(copied.unwrap_err().code, ErrorCode::Disk);
    assert!(!disk.0.join("copy.db").exists());
}
