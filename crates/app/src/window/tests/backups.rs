use super::*;
use nesso_host::storage::{Backup, backups};
use nesso_ui::language;

fn all(window: &Window) -> Vec<Backup> {
    backups(&window.ui.state.data_folder()).unwrap()
}

/// Answers the question whether to.
fn restore(window: &mut Window, backup: Backup) {
    window.update(move |nesso| nesso.question = Some(Question::Restore(backup)));
    window.click("Restore");
    restored(window);
}

/// Asks to close before the next frame, which is the first that can bring the answer.
fn restore_and_close(window: &mut Window, backup: Backup) {
    let handle = window.ui.state.handle.clone();
    handle.update(|nesso, tx| nesso.restore(backup, tx));
    window.ui.frame(0.1);
    assert!(window.ui.request_quit(QuitReason::User) == QuitResponse::Defer);
}

fn restored(window: &mut Window) {
    window.wait(|nesso| !matches!(nesso.phase, Phase::Working { .. }));
    window.frame();
}

/// Answers the system's dialog.
fn choose(window: &mut Window, path: &Path) {
    window.ui.resolve_file_dialog(Some(path.into())).unwrap();
    window.wait(|nesso| nesso.backups.is_idle());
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
    let handle = window.ui.state.handle.clone();
    handle.update(|nesso, tx| {
        let Some(Question::Restore(backup)) = nesso.question.take() else {
            panic!("it doesn't ask")
        };
        nesso.restore(backup, tx);
        // Nothing gets in the document meanwhile. The answer can come with the next frame.
        assert!(nesso.document().is_none());
        let project = json!({ "name": "Late" });
        assert!(nesso.run("project.create", project).is_none());
        nesso.refused = None;
    });
    window.ui.frame(0.1);
    restored(&mut window);
    assert!(window.names("project").is_empty());
    assert!(window.shows(&format!("Restored the copy: {oldest}"), &["status"]));

    // The present one is the latest now, with no older one deleted.
    let after = all(&window);
    assert_eq!(after[1..], before);
    restore(&mut window, after[0].clone());
    assert_eq!(window.names("project"), now);

    // Each is a change, and one that changes nothing leaves the last as it was.
    window.shortcut('z');
    assert!(window.names("project").is_empty());
    window.run("project.create", json!({ "name": "Since" }));
    let copies = Folder::new("same");
    fs::create_dir_all(&copies.0).unwrap();
    let path = copies.0.join("same.db");
    let Phase::Open(storage) = &window.ui.state.phase else {
        panic!("it isn't open")
    };
    storage.save_copy(path.clone()).recv().unwrap().unwrap();
    let date = before[2].date;
    restore(&mut window, Backup { path, date });
    let can_undo = |window: &Window| window.ui.state.done.as_ref().unwrap().can_undo;
    assert!(!can_undo(&window));
    assert_eq!(window.names("project"), ["Since"]);
    // Also if the last change went back to the same one.
    for changes in [true, false] {
        restore(&mut window, before[2].clone());
        assert_eq!(can_undo(&window), changes);
        assert!(window.names("project").is_empty());
    }
}

#[test]
fn a_plugin_turned_off_stays_off_after_restoring() {
    let mut window = Window::scene("settings-backups");
    let off = json!({ "review": false });
    window.update(|nesso| crate::settings::choose(nesso, "plugins", off));
    window.wait(|nesso| nesso.settings.saving.is_empty());
    let oldest = all(&window).pop().unwrap();
    restore(&mut window, oldest);
    let plugins = &window.ui.state.plugins;
    assert!(plugins.off.contains("review"));
    assert!(plugins.about.iter().any(|plugin| plugin.id == "review"));

    // Also if it is turned off meanwhile, whether going back works or not.
    for (on, works) in [(true, true), (false, false)] {
        let backup = all(&window).pop().unwrap();
        if !works {
            fs::write(&backup.path, "damaged").unwrap();
        }
        let handle = window.ui.state.handle.clone();
        handle.update(move |nesso, tx| {
            nesso.restore(backup, tx);
            nesso.settings.choices.off = (!on).then(|| "review".into()).into_iter().collect();
            nesso.enable_plugins(plugins::bundled());
        });
        window.ui.frame(0.1);
        restored(&mut window);
        assert_eq!(window.ui.state.plugins.off.contains("review"), !on);
    }
}

#[test]
fn a_plugin_that_going_back_would_start_leaves_undo() {
    let mut window = Window::scene("settings-backups");
    let copies = Folder::new("old-form");
    fs::create_dir_all(&copies.0).unwrap();
    let path = copies.0.join("copy.db");
    let to = path.clone();
    window.update(move |nesso| {
        let [_, review, ..] = plugins::bundled();
        let old = include_str!("../../../../../plugins/review/package.json");
        let old = old.replace("\"version\": 1", "\"version\": 0");
        nesso.start([review.with("package.json", old)]);
        let Phase::Open(storage) = &nesso.phase else {
            panic!("it isn't open")
        };
        storage.save_copy(to).recv().unwrap().unwrap();
        let concept = nesso.run("concept.create", json!({ "name": "Rated" }));
        let rating = json!({ "concept": concept.unwrap()["id"], "rating": 3 });
        nesso.run("review.rate", rating).unwrap();
        // Its records have the old form, so the new one can't start.
        nesso.start(plugins::bundled());
        assert!(nesso.plugins.refusal("review").is_some());
    });
    let date = now();
    restore(&mut window, Backup { path, date });
    assert!(window.names("concept").is_empty());
    assert!(window.ui.state.done.as_ref().unwrap().can_undo);
    window.shortcut('z');
    assert_eq!(window.names("concept"), ["Rated"]);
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
    restore(&mut window, latest);
    let names = window.names("project");
    assert!(names.iter().any(|name| name.contains('!')), "{names:?}");
}

#[test]
fn a_restore_that_fails_leaves_the_document_and_says_why() {
    let mut window = Window::scene("settings-backups");
    let now = window.names("project");
    let backup = all(&window).pop().unwrap();
    fs::write(&backup.path, "damaged").unwrap();
    restore(&mut window, backup);
    assert_eq!(window.names("project"), now);
    let why = window.ui.state.refused.clone().unwrap();
    assert!(why.starts_with("This copy can't be used"), "{why}");

    // It goes once another works.
    let latest = all(&window).remove(0);
    restore(&mut window, latest);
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
        nesso.apply(Effect::ShowRestored(Err(error), false), tx);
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
    window.wait(|nesso| matches!(nesso.phase, Phase::Closed));
}

#[test]
fn the_folder_and_a_copy_are_chosen_in_the_dialogs_of_the_system() {
    let disk = Folder::new("backups-folder");
    fs::create_dir_all(&disk.0).unwrap();
    let mut window = Window::scene("settings-backups");
    let before = all(&window);
    window.click("Folder: Change");
    choose(&mut window, &disk.0);
    // Today's is there at once.
    assert_eq!(all(&window).len(), 1);
    assert!(all(&window)[0].path.starts_with(&disk.0));
    assert!(before.iter().all(|backup| backup.path.exists()));

    window.click("Save a copy");
    let (_, options) = window.ui.file_dialog().expect("it asks where");
    let name = options.file_name.clone().unwrap();
    assert_eq!(name, format!("Nesso {}.db", language::day(now())));
    let to = disk.0.join(&name);
    choose(&mut window, &to);
    assert!(to.exists());
    assert!(window.shows(&format!("Saved {name}"), &["status"]));

    // Over the document itself.
    window.click("Save a copy");
    let own = window.ui.state.data_folder().join("nesso.db");
    choose(&mut window, &own);
    let why = window.ui.state.refused.clone().unwrap();
    assert!(why.contains("its own files"), "{why}");
}
