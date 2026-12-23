use super::*;

fn open(window: &mut Window) {
    window.wait(|nesso| matches!(nesso.phase, Phase::Open(_)));
    window.frame();
}

fn recovery(nesso: &Nesso) -> Option<&Recovery> {
    match &nesso.phase {
        Phase::NotOpen((_, recovery)) => recovery.as_ref(),
        _ => None,
    }
}

fn shown(window: &Window, button: &str) -> bool {
    middle(&window.ui.accessibility_json(), button).is_some()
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
    open(&mut window);
    assert!(window.names("project").is_empty());
    assert!(older.path.exists(), "the backups weren't set aside");

    let mut window = Window::scene("damaged");
    window.click("Restore");
    open(&mut window);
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
    open(&mut window);
    assert!(window.names("project").is_empty());
    assert!(window.ui.state.explorer.empty);

    let mut window = Window::scene("damaged-without-backups");
    assert!(!shown(&window, "Restore"));
    window.click("Start from empty");
    open(&mut window);
}

#[test]
fn a_document_open_elsewhere_is_not_replaced() {
    let folder = Folder::new("elsewhere");
    let storage = folder.open().unwrap();
    let mut window = Window::new();
    window.ui.state.open(Ok(folder.0.clone()), &Json::Null);
    window.wait(|nesso| matches!(nesso.phase, Phase::NotOpen(_)));
    window.frame();
    assert!(shown(&window, "Quit"));
    assert!(!shown(&window, "Restore") && !shown(&window, "Start from empty"));
    // Also if the other window opened it after this one offered to replace it.
    for start in [Start::Empty, Start::Backup(PathBuf::new())] {
        let (error, recovery) = load(&folder.0, start, |_| {}).err().unwrap();
        assert_eq!((error.code, recovery), (ErrorCode::InUse, None));
    }
    storage.close().map_err(|(_, error)| error).unwrap();
}
