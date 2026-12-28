//! Two files never write with the id of one computer.

use super::*;
use std::time::UNIX_EPOCH;

fn computer(folder: &Folder) -> String {
    let query = "SELECT computer FROM document";
    folder
        .sqlite()
        .query_row(query, [], |row| row.get(0))
        .unwrap()
}

/// Opens it and changes it, and gives the computer that wrote.
fn write(folder: &Folder, name: &str) -> String {
    let mut storage = folder.open().unwrap();
    apply(&mut storage, vec![rename(id('a'), name)]).unwrap();
    let marked = &storage.document().marked()[&id('a')];
    let wrote = marked.fields["name"].1.computer.to_string();
    storage.close_well();
    assert_eq!(computer(folder), wrote);
    wrote
}

#[test]
fn a_document_stays_on_its_computer() {
    let folder = Folder::new();
    saved(&folder);
    let first = computer(&folder);
    assert_eq!(first.len(), 12);
    assert_eq!(write(&folder, "again"), first);
    folder.sqlite().execute_batch("VACUUM").unwrap();
    assert_eq!(write(&folder, "vacuumed"), first);
    let away = folder.0.join("away.db");
    fs::rename(folder.database(), &away).unwrap();
    fs::rename(&away, folder.database()).unwrap();
    assert_eq!(write(&folder, "renamed"), first);
    crash_after_saving(&folder);
    assert_eq!(write(&folder, "crashed"), first);
}

#[test]
fn another_file_is_another_computer() {
    let folder = Folder::new();
    saved(&folder);
    let mut known = vec![computer(&folder)];
    let mut check = |folder: &Folder| {
        let now = write(folder, "elsewhere");
        assert!(!known.contains(&now));
        known.push(now);
    };

    let copied = Folder::new();
    fs::copy(folder.database(), copied.database()).unwrap();
    #[cfg(windows)]
    {
        use std::{fs::FileTimes, os::windows::fs::FileTimesExt};
        let made = fs::metadata(folder.database()).unwrap().created().unwrap();
        let copy = fs::File::options()
            .write(true)
            .open(copied.database())
            .unwrap();
        copy.set_times(FileTimes::new().set_created(made)).unwrap();
        assert_eq!(copy.metadata().unwrap().created().unwrap(), made);
    }
    check(&copied);

    let backup = backups(&folder.0).unwrap();
    assert!(backup.is_empty());
    folder.open().unwrap().close_well();
    let backup = backups(&folder.0).unwrap().remove(0).path;
    // By hand, over the same file and in its place, and by Nesso.
    fs::copy(&backup, folder.database()).unwrap();
    check(&folder);
    let put = folder.0.join("put.db");
    fs::copy(&backup, &put).unwrap();
    fs::rename(&put, folder.database()).unwrap();
    check(&folder);
    fs::write(folder.database(), "damaged").unwrap();
    restore(&folder.0, &backup, NOW).unwrap();
    check(&folder);
}

#[cfg(windows)]
#[test]
fn a_relative_data_path_with_different_case_keeps_the_computer() {
    let folder = Folder::new();
    let data = Folder(folder.0.join("Data"));
    saved(&data);
    let result = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "--nocapture",
            "storage::tests::identity::reopen_from_data",
        ])
        .current_dir(&folder.0)
        .env("NESSO_DATA", "data")
        .env("NESSO_TEST_COMPUTER", computer(&data))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    let reopened = stdout
        .lines()
        .any(|line| line == "reopened with the same computer");
    assert!(result.status.success() && reopened, "{stdout}");
}

#[cfg(windows)]
#[test]
#[ignore = "run in another process with a relative NESSO_DATA"]
fn reopen_from_data() {
    let folder = data_folder().unwrap();
    let storage = Storage::open(&folder, || NOW, |_| {}).unwrap();
    assert_eq!(
        &**storage.document().computer(),
        std::env::var("NESSO_TEST_COMPUTER").unwrap()
    );
    // Taking and closing the metadata handle must leave SQLite's exclusive lock in place.
    let other = database::connect(
        &backup::database_path(&folder),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let error = database::read(&other).unwrap_err();
    assert_eq!(error.code, ErrorCode::InUse);
    storage.close_well();
    println!("\nreopened with the same computer");
}

#[cfg(windows)]
#[test]
fn moving_the_data_folder_changes_its_computer() {
    let parent = Folder::new();
    let from = Folder(parent.0.join("from"));
    saved(&from);
    let known = computer(&from);
    let to = Folder(parent.0.join("to"));
    fs::rename(&from.0, &to.0).unwrap();
    assert_ne!(write(&to, "moved"), known);
}

#[test]
fn a_file_that_can_not_be_told_from_a_copy_is_always_another_computer() {
    let made = |nanos| Ok(UNIX_EPOCH + Duration::from_nanos(nanos));
    assert_eq!(database::identity(7, made(500)).unwrap(), "7 500");
    assert_eq!(database::identity(7, made(0)), None);
    let unknown = database::identity(7, Err(io::ErrorKind::Unsupported.into()));
    assert_eq!(unknown, None);

    let folder = Folder::new();
    saved(&folder);
    let mut known = vec![computer(&folder)];
    for _ in 0..3 {
        let mut db = database::connect(&folder.database(), OpenFlags::default()).unwrap();
        let mut document = database::read(&db).unwrap();
        let moved = database::moved(&db, unknown.clone(), &mut document).unwrap();
        database::write(&mut db, &moved).unwrap();
        drop(db);
        assert!(!known.contains(&computer(&folder)));
        known.push(computer(&folder));
    }
}

#[test]
fn nothing_is_written_before_the_new_computer() {
    let (folder, copied) = (Folder::new(), Folder::new());
    saved(&folder);
    let first = computer(&folder);
    fs::copy(folder.database(), copied.database()).unwrap();
    // As with a full disk.
    let refuse = "CREATE TRIGGER full BEFORE UPDATE ON document
        BEGIN SELECT RAISE(ABORT, 'full'); END";
    copied.sqlite().execute_batch(refuse).unwrap();
    let mut storage = copied.open().unwrap();
    apply(&mut storage, vec![rename(id('a'), "later")]).unwrap();
    assert_eq!(storage.finish().unwrap_err().code, ErrorCode::Disk);
    let on_disk = |storage: &Storage| {
        storage.run_on_writer(|db| {
            let query = "SELECT computer, changed FROM document, records";
            let row = db.query_row(query, [], |row| Ok((row.get(0)?, row.get(1)?)));
            row.unwrap()
        })
    };
    let (computer, changed): (String, String) = on_disk(&storage);
    assert_eq!(computer, first);
    assert!(changed.contains(&first));

    storage.run_on_writer(|db| db.execute_batch("DROP TRIGGER full").unwrap());
    storage.retry();
    storage.finish().unwrap();
    let (computer, changed) = on_disk(&storage);
    assert_ne!(computer, first);
    assert!(changed.contains(&computer));
    storage.close_well();
}
