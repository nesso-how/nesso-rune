use super::*;
use crate::storage::backup::{backup_folder, choose_backup_folder, go_back};
use std::{os::unix::fs::PermissionsExt, path::Path};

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

fn set_mode(path: &Path, mode: u32) {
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
    std::os::unix::fs::symlink(place, &link).unwrap();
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
    fs::write(folder.database(), "damaged").unwrap();
    set_mode(&disk.0, 0o500);
    let started = start_from_empty(&folder.0, NOW + DAY);
    set_mode(&disk.0, 0o700);
    started.unwrap();
    assert_eq!(backup_folder(&folder.0), Ok(folder.0.join("backups")));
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
    go_back(&folder.0, &oldest.path, before[0].date).unwrap();
    let after = backups(&folder.0).unwrap();
    assert_eq!(after[1..], before);
    assert_eq!(read(&after[0].path), ["day 8"]);
    assert_eq!(content(&folder), expected);

    // And back again, and then to each of them, opening the document every time.
    for backup in after.iter().chain(&before) {
        go_back(&folder.0, &backup.path, NOW + 8 * DAY).unwrap();
        let storage = open_on(&folder, 8);
        storage.settle();
        assert_eq!(names(storage.document()), read(&backup.path));
        storage.close_well();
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
    go_back(&folder.0, &oldest.path, NOW).unwrap();
    content(&folder);
    assert_eq!(kept(&folder)[0], ["day 8"]);
}

#[test]
fn going_back_does_nothing_if_any_step_fails() {
    let (folder, disk) = (with_backups("old"), Folder::new());
    let old = backups(&folder.0).unwrap().remove(0).path;
    choose(&folder, &disk.0);
    change(&folder, 1, "present");
    let place = backups(&folder.0).unwrap().remove(0).path;
    let place = place.parent().unwrap();
    let refused = |backup: &Path, code| {
        let error = go_back(&folder.0, backup, NOW + 2 * DAY).unwrap_err();
        assert_eq!(error.code, code);
        assert!(!folder.0.join("nesso.part").exists());
        assert_eq!(content(&folder), ["present"]);
    };

    let damaged = folder.0.join("backups/damaged");
    fs::write(&damaged, "nothing").unwrap();
    refused(&damaged, ErrorCode::UnusableBackup);
    refused(&folder.0.join("backups/gone"), ErrorCode::Disk);
    // The present one can't be saved.
    set_mode(place, 0o500);
    refused(&old, ErrorCode::Disk);
    set_mode(place, 0o700);
    let away = disk.0.join("away");
    fs::rename(place, &away).unwrap();
    refused(&old, ErrorCode::NoBackupFolder);
    fs::rename(&away, place).unwrap();
    let storage = folder.open().unwrap();
    let in_use = go_back(&folder.0, &old, NOW).unwrap_err();
    assert_eq!(in_use.code, ErrorCode::InUse);
    storage.close_well();

    go_back(&folder.0, &old, NOW + 2 * DAY).unwrap();
    assert_eq!(content(&folder), ["old"]);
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

#[test]
fn a_copy_never_replaces_what_is_of_nesso_or_half_a_file() {
    let (folder, disk) = (with_backups("saved"), Folder::new());
    choose(&folder, &disk.0);
    let mut storage = folder.open().unwrap();
    storage.settle();
    let backup = backups(&folder.0).unwrap().remove(0).path;
    let copy = |to: PathBuf| storage.save_copy(to).recv().unwrap().map_err(|it| it.code);
    let link = disk.0.join("link");
    std::os::unix::fs::symlink(&folder.0, &link).unwrap();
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
