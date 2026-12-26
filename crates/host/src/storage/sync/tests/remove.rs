use super::{super::exchange::Removal, *};

/// Two linked computers, with the last work of the second still to take in on the first.
fn pair() -> (Machine, Machine) {
    let mut one = Machine::linked();
    one.apply(vec![concept(id('a'), "first")]);
    one.round();
    let mut two = Machine::new();
    carry(&one, &two, || Fault::None);
    two.link(None).unwrap();
    two.round();
    two.apply(vec![concept(id('b'), "second")]);
    two.round();
    two.apply(vec![concept(id('c'), "third")]);
    two.round();
    carry(&two, &one, || Fault::None);
    (one, two)
}

fn remove(one: &mut Machine, computer: &Computer) -> Result<(), Error> {
    one.exchange = None;
    let done = one.storage().remove_computer(computer);
    one.start();
    done
}

fn third(one: &Machine, two: &Machine) {
    let mut three = Machine::new();
    carry(one, &three, || Fault::None);
    three.link(None).unwrap();
    three.round();
    assert_eq!(content(three.document()), content(two.document()));
}

#[test]
fn a_third_computer_reads_everything_after_removal() {
    let (mut one, mut two) = pair();
    let computer = two.document().computer().clone();
    remove(&mut one, &computer).unwrap();
    assert!(!one.folder_of(&two).exists());
    assert_eq!(content(one.document()), content(two.document()));
    third(&one, &two);

    fs::remove_dir_all(two.own_folder()).unwrap();
    carry(&one, &two, || Fault::None);
    two.round();
    assert_ne!(two.document().computer(), &computer);
    carry(&two, &one, || Fault::None);
    one.round();
    assert_eq!(one.status().computers[0].id, *two.document().computer());
}

#[test]
fn removal_stops_if_the_rest_cant_be_read() {
    let (mut one, two) = pair();
    let computer = two.document().computer().clone();
    let path = one.folder_of(&two);
    let last = path.join(two.files().last().unwrap());
    fs::write(&last, "not readable").unwrap();
    let own = one.files();
    let theirs = files(&path);
    assert!(remove(&mut one, &computer).is_err());
    assert_eq!(files(&path), theirs);
    assert_eq!(one.files(), own);
}

#[test]
fn removal_waits_when_the_folder_arrives_first() {
    removal_waits_for_the_first_files(Fault::Late);
}

#[test]
fn removal_waits_when_only_placeholders_arrive() {
    removal_waits_for_the_first_files(Fault::Placeholder);
}

fn removal_waits_for_the_first_files(fault: Fault) {
    let (mut one, two) = pair();
    let path = one.folder_of(&two);
    fs::remove_dir_all(&path).unwrap();
    carry(&two, &one, || fault);
    let theirs = files(&path);
    let own = one.files();

    assert_eq!(
        remove(&mut one, two.document().computer()),
        Err(not_ready(Unreadable::Partial)),
    );
    assert!(path.is_dir());
    assert_eq!(files(&path), theirs);
    assert_eq!(one.files(), own);
}

#[test]
fn removal_waits_for_the_last_placeholder() {
    let (mut one, two) = pair();
    let path = one.folder_of(&two);
    fs::remove_file(path.join(two.files().last().unwrap())).unwrap();
    one.round();
    carry(&two, &one, || Fault::Placeholder);
    let theirs = files(&path);
    let own = one.files();

    assert_eq!(
        remove(&mut one, two.document().computer()),
        Err(not_ready(Unreadable::Partial)),
    );
    assert_eq!(files(&path), theirs);
    assert_eq!(one.files(), own);
}

#[test]
fn removal_accepts_an_empty_folder_already_read() {
    let (mut one, two) = pair();
    let path = one.folder_of(&two);
    one.round();
    for name in files(&path) {
        fs::remove_file(path.join(name)).unwrap();
    }
    remove(&mut one, two.document().computer()).unwrap();
    assert!(!path.exists());
    third(&one, &two);
}

#[test]
fn removal_ignores_a_placeholder_already_read() {
    let (mut one, two) = pair();
    let path = one.folder_of(&two);
    one.round();
    fs::remove_file(path.join(two.files().last().unwrap())).unwrap();
    carry(&two, &one, || Fault::Placeholder);
    remove(&mut one, two.document().computer()).unwrap();
    assert!(!path.exists());
    third(&one, &two);
}

fn published(one: &mut Machine, computer: &Computer) -> Removal {
    one.exchange = None;
    one.storage().pause();
    let storage = one.storage();
    let mut exchange = Exchange::new(
        Writes::new(storage.queue.clone()),
        channel().0,
        storage.clock.clone(),
        Arc::new(|_| {}),
    );
    exchange.name = "Studio".into();
    exchange.save_for_removal(storage, computer).unwrap()
}

#[test]
fn a_placeholder_that_arrives_after_publication_stays() {
    let (mut one, mut two) = pair();
    let path = one.folder_of(&two);
    let removal = published(&mut one, two.document().computer());
    two.apply(vec![concept(id('d'), "late")]);
    two.round();
    carry(&two, &one, || Fault::Placeholder);
    let placeholder = format!(".{}.icloud", two.files().last().unwrap());
    assert!(path.join(&placeholder).is_file());

    assert_eq!(removal.delete(), Err(not_ready(Unreadable::Partial)));
    assert!(path.join(placeholder).is_file());
}

#[test]
fn removal_can_be_interrupted_before_or_after_each_step() {
    for stop_after in 0..5 {
        let (mut one, two) = pair();
        let computer = two.document().computer().clone();
        let path = one.folder_of(&two);
        if stop_after == 1 {
            // The exchange takes in the data but can't publish the replacement full file.
            let blocked = one.own_folder().join("~2.tmp");
            fs::create_dir(&blocked).unwrap();
            assert!(remove(&mut one, &computer).is_err());
            assert_eq!(content(one.document()), content(two.document()));
            assert_eq!(files(&path), two.files());
            fs::remove_dir(blocked).unwrap();
        } else if stop_after >= 2 {
            let removal = published(&mut one, &computer);
            if stop_after == 3 {
                fs::remove_file(path.join("1.full.json")).unwrap();
            }
            if stop_after == 4 {
                removal.delete().unwrap();
            }
        }
        one.stop();
        if path.exists() {
            remove(&mut one, &computer).unwrap();
        }
        assert!(!path.exists());
        assert_eq!(content(one.document()), content(two.document()));
        third(&one, &two);
    }
}

#[test]
fn a_file_replaced_after_publication_stays() {
    let (mut one, two) = pair();
    let computer = two.document().computer().clone();
    let path = one.folder_of(&two).join(two.files().last().unwrap());
    let removal = published(&mut one, &computer);
    fs::write(&path, "replaced").unwrap();
    assert!(removal.delete().is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "replaced");
}

#[test]
fn a_file_that_arrives_while_removing_a_computer_stays() {
    let (mut one, mut two) = pair();
    let computer = two.document().computer().clone();
    let path = one.folder_of(&two);
    let removal = published(&mut one, &computer);
    two.apply(vec![concept(id('d'), "late")]);
    two.round();
    carry(&two, &one, || Fault::None);
    assert!(removal.delete().is_err());
    assert!(path.join(two.files().last().unwrap()).is_file());

    one.start();
    remove(&mut one, &computer).unwrap();
    assert!(!path.exists());
    third(&one, &two);
}

#[test]
fn removal_ignores_finder_metadata() {
    let (mut one, two) = pair();
    let path = one.folder_of(&two);
    fs::write(path.join(".DS_Store"), "Finder metadata").unwrap();
    remove(&mut one, two.document().computer()).unwrap();
    assert!(!path.exists());
    third(&one, &two);
}

#[test]
fn removal_does_not_read_an_old_file_again() {
    let (mut one, two) = pair();
    one.round();
    let path = one.folder_of(&two);
    fs::write(path.join(two.files().first().unwrap()), "not readable").unwrap();
    remove(&mut one, two.document().computer()).unwrap();
    assert!(!path.exists());
    third(&one, &two);
}

#[cfg(unix)]
#[test]
fn only_the_exact_folder_of_another_computer_can_go() {
    use std::os::unix::fs::symlink;
    let (mut one, two) = pair();
    let own = one.document().computer().clone();
    let path = one.folder_of(&two);
    let computer = two.document().computer().clone();
    let away = Folder::new();
    let moved = away.0.join("other");
    fs::rename(&path, &moved).unwrap();
    symlink(&moved, &path).unwrap();
    for invalid in [own, "../not-a-computer".into(), computer] {
        assert!(remove(&mut one, &invalid).is_err());
    }
    assert!(path.is_symlink());
    assert!(!files(&moved).is_empty());
    assert!(!one.files().is_empty());
}
