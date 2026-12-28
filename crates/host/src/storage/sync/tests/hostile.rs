//! Files that Nesso didn't write, or that someone changed.

use super::*;

/// A computer that shares nothing yet, and the folder of another, with its first file.
fn waiting_for() -> (Machine, Machine, PathBuf, String) {
    let mut one = Machine::linked();
    one.storage()
        .declare("test.node".into(), node_type())
        .unwrap();
    let ends = [("project", id('f')), ("concept", id('a'))];
    let ends = ends.map(|(name, id)| (name, Value::Ref(id)));
    let membership: Id = format!("membership:{}:{}", id('f'), id('a')).into();
    let node = [
        ("membership", Value::Ref(membership.clone())),
        ("x", Value::Number(1.5)),
    ];
    let node_id = format!("test.node:{membership}").into();
    one.apply(vec![
        concept(id('a'), "name"),
        create("project", id('f'), fields([("name", text(""))])),
        create("membership", membership, fields(ends)),
        create("test.node", node_id, fields(node)),
    ]);
    one.apply(vec![Operation::Update {
        id: id('a'),
        fields: [("note".into(), Some(text("Note")))].into(),
    }]);
    one.round();
    let two = Machine::new();
    carry(&one, &two, || Fault::None);
    let mut two = two;
    two.link(None).unwrap();
    let path = two.folder_of(&one).join("1.full.json");
    let text = fs::read_to_string(&path).unwrap();
    (one, two, path, text)
}

#[test]
fn a_file_that_is_not_valid_changes_nothing() {
    let (one, mut two, path, whole) = waiting_for();
    let computer = &**one.document().computer();
    let node = "{\"@id\":\"membership";
    let changes = [
        // As a whole.
        ("{\"format\"", "[{\"format\""),
        ("\"format\":1", "\"format\":0"),
        ("\"format\":1", "\"format\":\"1\""),
        ("\"format\":1,", "\"format\":1,\"more\":2,"),
        ("\"full\":true", "\"full\":1"),
        ("\"full\":true", "\"full\":false"),
        ("\"number\":1", "\"number\":7"),
        ("\"number\":1", "\"number\":1e99"),
        ("\"name\":\"Studio\"", "\"name\":\"\""),
        ("\"name\":\"Studio\"", "\"name\":\"a\\nb\""),
        ("\"name\":\"Studio\"", "\"name\":\"a\\u202eb\""),
        ("\"computer\":\"", "\"computer\":\"../"),
        // Its types.
        (
            "\"type\":\"concept\",\"version\":1",
            "\"type\":\"concept\",\"version\":9",
        ),
        ("\"type\":\"concept\"", "\"type\":\"idea\""),
        ("\"type\":\"concept\",", "\"type\":\"concept\",\"more\":1,"),
        ("\"x\":\"number\"", "\"x\":\"list\""),
        ("\"records\":", "\"record\":"),
        // Its records.
        ("\"fields\":{\"name\":\"name\"", "\"fields\":{\"name\":7"),
        (
            "\"fields\":{\"name\":\"name\"",
            "\"fields\":{\"other\":\"name\"",
        ),
        ("\"fields\":{\"name\":\"name\"", "\"fields\":{\"name\":null"),
        ("\"x\":1.5", "\"x\":1e999"),
        ("\"changed\":{", "\"changed\":{\"x\":\"1\","),
        ("\"changed\":", "\"change\":"),
        ("{\n\"a0000000", "{\n\"A0000000"),
        // Here all but the nodes is taken in, and a value with a known mark is never looked at.
        ("\"key\":[\"membership\"]", "\"key\":[\"nothing\"]"),
        (node, "{\"@id\":\"membershiq"),
    ];
    for (from, to) in changes {
        assert!(whole.contains(from), "{from}");
        fs::write(&path, whole.replacen(from, to, 1)).unwrap();
        two.round();
        let delay = two.delay();
        assert!(
            matches!(delay, Some(Delay::Damaged { file: 1, .. })),
            "{to}: {delay:?}"
        );
        assert_eq!(two.trouble(), None);
        let before = content(two.document());
        two.reopen();
        assert_eq!(content(two.document()), before);
        assert!(two.document().seen().get(computer).is_none());
    }
    fs::write(&path, &whole).unwrap();
    two.round();
    assert_eq!(two.delay(), None);
    assert_eq!(content(two.document()), content(one.document()));
}

#[test]
fn only_plain_files_with_exact_names_are_read() {
    let (one, mut two, path, whole) = waiting_for();
    let folder = path.parent().unwrap().to_owned();
    fs::remove_file(&path).unwrap();
    for name in [
        "1.full 2.json",
        "1.full (conflicted copy).json",
        "01.full.json",
        "+1.full.json",
        "0.full.json",
        "-1.full.json",
        "1.FULL.json",
        "1.full.json.tmp",
        "99999999999999999999.full.json",
        "9223372036854775807.full.json",
        "~1.tmp",
    ] {
        fs::write(folder.join(name), &whole).unwrap();
    }
    let others = [
        folder.with_file_name("notes"),
        folder.with_file_name("ABCDEF012345"),
    ];
    for other in &others {
        fs::create_dir(other).unwrap();
        fs::write(other.join("1.full.json"), &whole).unwrap();
    }
    fs::write(folder.with_file_name("0123456789ab"), "a file").unwrap();
    two.round();
    assert_eq!(two.delay(), Some(Delay::Waiting));
    assert!(content(two.document()).0.is_empty());
    // On macOS it takes the place of the one with the exact name.
    fs::remove_file(folder.join("1.FULL.json")).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let away = two.data.0.join("away.json");
        fs::write(&away, &whole).unwrap();
        symlink(&away, &path).unwrap();
        two.round();
        assert!(matches!(two.delay(), Some(Delay::Waiting)));
        fs::remove_file(&path).unwrap();
        // Writing never goes through one either.
        let next = two.files().len() + 1;
        symlink(&away, two.own_folder().join(format!("~{next}.tmp"))).unwrap();
        two.apply(vec![concept(id('7'), "mine")]);
        two.round();
        assert_eq!(two.files().len(), next);
        assert_eq!(fs::read_to_string(&away).unwrap(), whole);
    }
    let mut new = Machine::linked();
    let away = Folder::new();
    crate::storage::tests::link_dir(&away.0, &new.own_folder());
    new.apply(vec![concept(id('7'), "mine")]);
    new.round();
    assert!(matches!(new.trouble(), Some(Trouble::Failed(_))));
    assert_eq!(fs::read_dir(&away.0).unwrap().count(), 0);

    // A file over the limit is never read. Keep it small enough for Windows, where it may use disk.
    let large = fs::File::create(&path).unwrap();
    large.set_len((256 << 20) + 1).unwrap();
    drop(large);
    two.round();
    let delay = two.delay();
    assert!(
        matches!(&delay, Some(Delay::Damaged { reason, .. }) if reason == "it is too large"),
        "{delay:?}"
    );
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    two.round();
    assert!(matches!(two.delay(), Some(Delay::Waiting)));
    drop(one);
}

#[test]
fn a_waiting_record_that_is_not_valid_stops_nothing_else() {
    let (_one, mut two, path, whole) = waiting_for();
    let other = || RecordType {
        version: 9,
        ..node_type()
    };
    two.storage().declare("test.node".into(), other()).unwrap();
    // Valid for its declaration, but with an id that isn't made of its key.
    let bad = whole.replace("\"test.node:membership", "\"test.node:other");
    fs::write(&path, bad).unwrap();
    two.round();
    assert_eq!(two.status().waiting, [("test.node".into(), 1)]);
    two.storage()
        .declare("test.node".into(), node_type())
        .unwrap();
    two.round();
    assert_eq!(two.status().waiting, [("test.node".into(), 1)]);
    assert!(!two.status().arrived);
    let rejected = two.status().rejected.unwrap();
    assert!(rejected.contains("test.node:other"), "{rejected}");
    two.apply(vec![concept(id('7'), "mine")]);
    let before = two.files().len();
    two.round();
    assert_eq!(two.files().len(), before + 1);
    assert_eq!(two.status().rejected, Some(rejected));
    two.storage().declare("test.node".into(), other()).unwrap();
    two.round();
    assert_eq!(two.status().rejected, None);
}

#[test]
fn what_waits_can_not_be_dated_far_ahead_either() {
    let (_one, mut two, path, whole) = waiting_for();
    let other = RecordType {
        version: 9,
        ..node_type()
    };
    two.storage().declare("test.node".into(), other).unwrap();
    let node = whole.find("\"test.node:").unwrap();
    let (before, node) = whole.split_at(node);
    let ahead = (NOW + 3 * MOST_AHEAD).to_string();
    let digits = ahead.len();
    let date = node.find(&NOW.to_string()[..5]).unwrap();
    let node = format!("{}{ahead}{}", &node[..date], &node[date + digits..]);
    fs::write(&path, format!("{before}{node}")).unwrap();
    two.round();
    let delay = two.delay();
    assert!(matches!(delay, Some(Delay::Damaged { .. })), "{delay:?}");
    assert!(two.waiting().is_empty());
}

#[test]
fn a_file_corrected_while_it_was_taken_in_is_read_again() {
    let (one, mut two, path, whole) = waiting_for();
    let bad = whole.replace("\"key\":[\"membership\"]", "\"key\":[\"nothing\"]");
    fs::write(&path, bad).unwrap();
    two.wait(MINUTE);
    assert!(two.status().arrived);
    fs::write(&path, &whole).unwrap();
    two.round();
    assert_eq!(two.delay(), None);
    assert_eq!(content(two.document()), content(one.document()));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_file_with_anything_in_it_leaves_the_document_valid(
        changes in vec((any::<prop::sample::Index>(), any::<u8>(), 0..4_usize), 1..4),
    ) {
        thread_local! {
            static START: (String, String) = {
                let (one, _, _, whole) = waiting_for();
                (whole, one.document().computer().to_string())
            };
        }
        let (whole, computer) = START.with(Clone::clone);
        let mut two = Machine::new();
        let folder = two.shared.0.join(&computer);
        fs::create_dir(&folder).unwrap();
        let path = folder.join("1.full.json");
        fs::write(&path, &whole).unwrap();
        two.link(None).unwrap();
        let mut bytes = whole.into_bytes();
        for (at, byte, cut) in changes {
            let at = at.index(bytes.len());
            let end = (at + cut).min(bytes.len());
            bytes.splice(at..end, [byte]);
        }
        fs::write(&path, bytes).unwrap();
        two.round();
        let before = content(two.document());
        two.reopen();
        prop_assert_eq!(content(two.document()), before);
    }
}
