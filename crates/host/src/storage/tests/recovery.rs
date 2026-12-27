use super::*;
use crate::storage::backup::moves;

/// A damaged document with a log, and backups that hold "saved", latest first.
fn damaged<const N: usize>(days: [i64; N]) -> Folder {
    let folder = Folder::new();
    saved(&folder);
    fs::create_dir(folder.0.join("backups")).unwrap();
    for day in days {
        let path = folder
            .0
            .join(format!("backups/nesso-2026-12-{day}T091500Z.db"));
        let path = path.to_str().unwrap();
        folder.sqlite().execute("VACUUM INTO ?1", [path]).unwrap();
    }
    crash_after_saving(&folder);
    fs::write(folder.database(), "damaged").unwrap();
    fs::write(folder.0.join("nesso.db-shm"), "index").unwrap();
    folder
}

/// The day of the backup offered, if the document can be replaced at all.
fn offered(folder: &Folder) -> Option<Option<i64>> {
    let error = folder.open().err().expect("it must not open");
    let recovery = recovery(&folder.0, &error).unwrap()?;
    Some(recovery.backup.map(|backup| 22 + (backup.date - NOW) / DAY))
}

/// What the files hold, whatever their names.
fn contents(folder: &Folder) -> Vec<Vec<u8>> {
    let mut contents: Vec<_> = folder.files().into_values().collect();
    contents.sort();
    contents
}

#[test]
fn the_latest_backup_that_can_be_read_is_offered() {
    let folder = damaged([22, 21, 20]);
    assert_eq!(offered(&folder), Some(Some(22)));
    for (day, next) in [(22, Some(21)), (21, Some(20)), (20, None)] {
        let name = format!("backups/nesso-2026-12-{day}T091500Z.db");
        fs::write(folder.0.join(name), "damaged").unwrap();
        assert_eq!(offered(&folder), Some(next));
    }
    fs::remove_dir_all(folder.0.join("backups")).unwrap();
    assert_eq!(offered(&folder), Some(None));
}

#[test]
fn a_document_that_may_be_fine_is_not_replaced() {
    let folder = Folder::new();
    let storage = folder.open().unwrap();
    storage.settle();
    assert_eq!(offered(&folder), None);
    let before = folder.files();
    let error = start_from_empty(&folder.0, NOW).unwrap_err();
    assert_eq!(error.code, ErrorCode::InUse);
    assert_eq!(folder.files(), before);
    storage.close_well();

    folder
        .sqlite()
        .pragma_update(None, "user_version", 3)
        .unwrap();
    assert_eq!(folder.refused(), ErrorCode::NewerFormat);
    assert_eq!(offered(&folder), None);
}

#[test]
fn a_document_that_opens_again_is_not_replaced() {
    let folder = damaged([22]);
    let backup = backups(&folder.0).unwrap().remove(0).path;
    // The document must be writable even if its backup isn't.
    let mut permissions = fs::metadata(&backup).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&backup, permissions).unwrap();
    restore(&folder.0, &backup, NOW).unwrap();
    let mut storage = folder.open().unwrap();
    apply(&mut storage, vec![rename(id('a'), "changed")]).unwrap();
    storage.close_well();

    // As from another window, which still offers to replace it.
    restore(&folder.0, &backup, NOW + 1_000).unwrap();
    start_from_empty(&folder.0, NOW + 1_000).unwrap();
    assert_eq!(names(folder.open().unwrap().document()), ["changed"]);
}

#[test]
fn starting_from_empty_sets_everything_aside() {
    let folder = damaged([22, 21]);
    let before = folder.files();
    start_from_empty(&folder.0, NOW).unwrap();
    let after = folder.files();
    assert_eq!(after.len(), before.len());
    for (path, content) in before {
        let name = path.strip_prefix(&folder.0).unwrap();
        let aside = "nesso-unreadable-2026-12-22T091500Z";
        let expected = match name.strip_prefix("backups") {
            Ok(backup) => PathBuf::from(format!("{aside}-backups")).join(backup),
            Err(_) => name.to_str().unwrap().replace("nesso", aside).into(),
        };
        assert_eq!(after[&folder.0.join(expected)], content);
    }
    let storage = folder.open().unwrap();
    assert!(names(storage.document()).is_empty());
}

#[test]
fn a_replacement_that_stops_halfway_can_be_done_again() {
    for from_empty in [false, true] {
        let all = moves(&damaged([22]).0, NOW, from_empty).unwrap().len();
        assert_eq!(all, 3 + usize::from(from_empty));
        for done in 0..=all {
            let folder = damaged([22]);
            let before = contents(&folder);
            for (from, to) in moves(&folder.0, NOW, from_empty).unwrap().drain(..done) {
                fs::rename(from, to).unwrap();
            }
            // Only once everything is aside there is nothing left to offer.
            if from_empty && done == all {
                assert!(names(folder.open().unwrap().document()).is_empty());
                continue;
            }
            assert_eq!(offered(&folder), Some(Some(22)), "{done}");
            let later = NOW + 1_000;
            if from_empty {
                start_from_empty(&folder.0, later).unwrap();
                assert_eq!(contents(&folder), before);
                assert!(names(folder.open().unwrap().document()).is_empty());
            } else {
                // What a stop leaves of the copy.
                fs::write(folder.0.join("nesso.part"), "half").unwrap();
                let backup = backups(&folder.0).unwrap().remove(0);
                restore(&folder.0, &backup.path, later).unwrap();
                let after = contents(&folder);
                assert!(before.iter().all(|content| after.contains(content)));
                assert_eq!(names(folder.open().unwrap().document()), ["saved"]);
            }
        }
    }
}
