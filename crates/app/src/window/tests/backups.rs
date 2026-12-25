use super::*;
use nesso_host::storage::{Backup, backups};
use nesso_ui::language;

fn all(window: &Window) -> Vec<Backup> {
    backups(&window.ui.state.data_folder()).unwrap()
}

/// Asks to restore the oldest, whose date is not today nor yesterday.
fn ask(window: &mut Window) -> Backup {
    let backup = all(window).pop().unwrap();
    let asked = backup.clone();
    window.update(move |nesso| nesso.question = Some(Question::Restore(asked)));
    backup
}

/// Asks to close before the next frame, which is the first that can bring the answer.
fn restore_and_close(window: &mut Window, backup: Backup) {
    let handle = window.ui.state.handle.clone();
    handle.update(|nesso, tx| nesso.restore(backup, tx));
    window.ui.frame(0.1);
    assert!(window.ui.request_quit(QuitReason::User) == QuitResponse::Defer);
}

fn restored(window: &mut Window) {
    window.wait(|nesso| !matches!(nesso.phase, Phase::Restoring { .. }));
    window.frame();
}

#[test]
fn a_backup_takes_the_place_of_the_open_document() {
    let mut window = Window::scene("settings-backups");
    let before = all(&window);
    assert_eq!(before.len(), 3);
    let now = window.names("project");
    let oldest = language::date(before[2].date);
    window.click(&format!("Restore: {oldest}"));
    window.click("Restore");
    assert!(window.ui.state.document().is_none());
    // Nothing gets in the document of before, nor in the next one.
    window.update(|nesso| {
        let project = json!({ "name": "Late" });
        assert!(nesso.run("project.create", project).is_none());
        nesso.refused = None;
    });
    restored(&mut window);
    assert!(window.names("project").is_empty());
    assert!(window.shows(&format!("Restored the copy: {oldest}"), &["status"]));

    // The present one is the latest now, with no older one deleted.
    let after = all(&window);
    assert_eq!(after[1..], before);
    let latest = after[0].clone();
    window.update(move |nesso| nesso.question = Some(Question::Restore(latest)));
    window.click("Restore");
    restored(&mut window);
    assert_eq!(window.names("project"), now);
}

#[test]
fn a_plugin_turned_off_stays_off_after_restoring() {
    let mut window = Window::scene("settings-backups");
    let off = json!({ "review": false });
    window.update(|nesso| crate::settings::choose(nesso, "plugins", off));
    window.wait(|nesso| nesso.settings.saving.is_empty());
    ask(&mut window);
    window.click("Restore");
    restored(&mut window);
    let plugins = &window.ui.state.plugins;
    assert!(plugins.off.contains("review"));
    assert!(plugins.about.iter().any(|plugin| plugin.id == "review"));
}

#[test]
fn what_is_being_written_is_in_the_backup_made_before_restoring() {
    let mut window = Window::scene("settings-backups");
    window.press(Key::Escape);
    window.click("Sleep");
    window.click_on("text-input", "Name");
    window.write("!");
    // Without the question, which would take the cursor from the field, and so save it.
    let oldest = all(&window).pop().unwrap();
    let handle = window.ui.state.handle.clone();
    handle.update(|nesso, tx| nesso.restore(oldest, tx));
    window.frame();
    restored(&mut window);
    let latest = all(&window).remove(0);
    window.update(move |nesso| nesso.question = Some(Question::Restore(latest)));
    window.click("Restore");
    restored(&mut window);
    let names = window.names("project");
    assert!(names.iter().any(|name| name.contains('!')), "{names:?}");
}

#[test]
fn a_restore_that_fails_leaves_the_document_and_says_why() {
    let mut window = Window::scene("settings-backups");
    let now = window.names("project");
    let backup = ask(&mut window);
    fs::write(&backup.path, "damaged").unwrap();
    window.click("Restore");
    restored(&mut window);
    assert_eq!(window.names("project"), now);
    let why = window.ui.state.refused.clone().unwrap();
    assert!(why.starts_with("This copy can't be used"), "{why}");

    // It goes once another works.
    let latest = all(&window).remove(0);
    window.update(move |nesso| nesso.question = Some(Question::Restore(latest)));
    window.click("Restore");
    restored(&mut window);
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn what_is_written_during_a_restore_that_fails_stays() {
    let mut window = Window::scene("settings-backups");
    window.press(Key::Escape);
    window.click("Sleep");
    window.click_on("text-input", "Name");
    window.write("!");
    let handle = window.ui.state.handle.clone();
    handle.update(|nesso, tx| {
        let error = fs::read("missing").unwrap_err().into();
        nesso.apply(Effect::ShowRestored(Err(error)), tx);
        details::finish_edit(nesso);
    });
    window.frame();
    assert!(window.names("project").contains(&"Sleep!".to_owned()));
}

#[test]
fn closing_while_a_backup_is_restored_waits_for_it() {
    let mut window = Window::scene("settings-backups");
    let backup = all(&window).pop().unwrap();
    let whole = fs::read(&backup.path).unwrap();
    // One that fails says so instead of closing.
    fs::write(&backup.path, "damaged").unwrap();
    restore_and_close(&mut window, backup.clone());
    restored(&mut window);
    assert!(window.ui.state.document().is_some());
    let why = window.ui.state.refused.clone().unwrap();
    assert!(why.starts_with("This copy can't be used"), "{why}");

    fs::write(&backup.path, whole).unwrap();
    restore_and_close(&mut window, backup);
    window.wait(|nesso| !matches!(nesso.phase, Phase::Restoring { .. }));
    assert!(matches!(window.ui.state.phase, Phase::Closing));
}

#[test]
fn the_folder_and_a_copy_are_chosen_in_the_dialogs_of_the_system() {
    let disk = Folder::new("backups-folder");
    fs::create_dir_all(&disk.0).unwrap();
    let mut window = Window::scene("settings-backups");
    let before = all(&window);
    window.click("Folder: Change");
    window.ui.resolve_file_dialog(Some(disk.0.clone())).unwrap();
    window.wait(|nesso| nesso.backups.is_idle());
    window.frame();
    // Today's is there at once.
    assert_eq!(all(&window).len(), 1);
    assert!(all(&window)[0].path.starts_with(&disk.0));
    assert!(before.iter().all(|backup| backup.path.exists()));

    window.click("Save a copy");
    let (_, options) = window.ui.file_dialog().expect("it asks where");
    let name = options.file_name.clone().unwrap();
    assert_eq!(name, format!("Nesso {}.db", language::day(now())));
    let to = disk.0.join(&name);
    window.ui.resolve_file_dialog(Some(to.clone())).unwrap();
    window.wait(|nesso| nesso.backups.is_idle());
    window.frame();
    assert!(to.exists());
    assert!(window.shows(&format!("Saved {name}"), &["status"]));

    // Over the document itself.
    window.click("Save a copy");
    let own = window.ui.state.data_folder().join("nesso.db");
    window.ui.resolve_file_dialog(Some(own)).unwrap();
    window.wait(|nesso| nesso.backups.is_idle());
    let why = window.ui.state.refused.clone().unwrap();
    assert!(why.contains("its own files"), "{why}");
}
