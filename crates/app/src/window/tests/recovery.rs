use super::*;
use nesso_host::ErrorCode;

fn recovery(nesso: &Nesso) -> Option<&Recovery> {
    match &nesso.phase {
        Phase::NotOpen((_, recovery)) => recovery.as_deref(),
        _ => None,
    }
}

#[test]
fn a_backup_is_restored_even_after_another_one_failed() {
    let mut window = Window::scene("damaged");
    let offered = recovery(&window.ui.state).unwrap().backup.clone().unwrap();
    // It breaks after it was offered, so the older one, still empty, is next.
    fs::write(&offered.path, "damaged").unwrap();
    window.click("Restore");
    window.wait(|nesso| recovery(nesso).is_some());
    let older = recovery(&window.ui.state).unwrap().backup.clone().unwrap();
    assert!(older.date < offered.date);
    window.click("Restore");
    window.wait_open();
    assert!(window.names("project").is_empty());
    assert!(older.path.exists(), "the backups weren't set aside");

    let mut window = Window::scene("damaged");
    window.click("Restore");
    window.wait_open();
    assert_eq!(window.names("project"), ["Memory"]);
}

#[test]
fn starting_from_empty_asks_only_if_there_is_a_backup() {
    let mut window = Window::scene("damaged");
    window.click("Start from empty");
    window.click("Cancel");
    assert!(recovery(&window.ui.state).is_some());
    window.click("Start from empty");
    assert!(window.ui.state.question.is_some());
    // Now it is the button of the question.
    window.click("Start from empty");
    assert!(window.ui.state.question.is_none());
    window.wait_open();
    assert!(window.names("project").is_empty());
    assert!(window.ui.state.explorer.empty);

    let mut window = Window::scene("damaged-without-backups");
    assert!(!window.shows("Restore", BUTTONS));
    window.click("Start from empty");
    window.wait_open();
}

#[test]
fn a_document_open_elsewhere_is_not_replaced() {
    let folder = Folder::new("elsewhere");
    let storage = folder.open().unwrap();
    let mut window = Window::new();
    window.ui.state.open(Ok(folder.0.clone()), &Json::Null);
    // Also if the other window opened it after this one offered to replace it. All together,
    // because each waits to see if it closes.
    let replace = |start| {
        let folder = folder.0.clone();
        thread::spawn(move || load(&folder, start, |_| {}).err().unwrap())
    };
    let replaced = [Start::Empty, Start::Backup(PathBuf::new())].map(replace);
    // Let the storage retries finish before timing how long the window takes to show its reply.
    for replaced in replaced {
        let (error, recovery) = replaced.join().unwrap();
        assert_eq!((error.code, recovery), (ErrorCode::InUse, None));
    }
    window.wait(|nesso| matches!(nesso.phase, Phase::NotOpen(_)));
    window.frame();
    assert!(window.shows("Quit", BUTTONS));
    assert!(!window.shows("Restore", BUTTONS) && !window.shows("Start from empty", BUTTONS));
    storage.close().map_err(|(_, error)| error).unwrap();
}

/// In English the translated text is the host's own, so this also fails if one of the two changes.
#[test]
fn a_translated_error_keeps_its_reason() {
    let folder = Folder::made("explained");
    let file = folder.0.join("nesso.db");
    fs::write(&file, "damaged").unwrap();
    let document = load(&folder.0, Start::Document, |_| {}).err().unwrap().0;
    let backup = nesso_host::import::read(&file).err().unwrap();
    fs::remove_file(&file).unwrap();
    folder.open().unwrap().close().map_err(|_| ()).unwrap();
    let mut bytes = fs::read(&file).unwrap();
    // Where SQLite keeps the number of the format.
    bytes[60..64].copy_from_slice(&1_u32.to_be_bytes());
    fs::write(&file, bytes).unwrap();
    let older = load(&folder.0, Start::Document, |_| {}).err().unwrap().0;
    assert_eq!(older.code, ErrorCode::OlderFormat);
    let disk = std::io::Error::other("full (really)").into();
    for (error, about) in [
        (document, About::Document),
        (older, About::Document),
        (backup, About::Backup),
        (disk, About::Document),
    ] {
        assert_eq!(explain(&error, about), error.message);
    }
}
