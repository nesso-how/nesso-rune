use super::*;
use crate::{details, sync};

fn choose(window: &mut Window, shared: &Folder) {
    window.click("Settings");
    window.click_on("list-item", "Sync");
    window.click("Shared folder: Choose folder");
    window
        .ui
        .resolve_file_dialog(Some(shared.0.clone()))
        .unwrap();
}

fn send(window: &mut Window) {
    window.update(|nesso| {
        let Phase::Open(storage) = &nesso.phase else {
            panic!("the document is open");
        };
        storage.send_everything();
    });
}

#[test]
fn closing_during_sync_saves_the_draft() {
    let folder = Folder::new("closing-during-sync");
    let mut window = Window::in_folder(&folder);
    window.click("New project");
    window.click_on("multiline-text-input", "Note");

    // Keep the worker's reply until after the window has been asked to close.
    let effects = step(&mut window.ui.state.phase, Event::Sync(sync::Work::Unlink));
    let Effects::One(Effect::Sync(mut storage, work)) = effects else {
        panic!("sync should take the document");
    };
    window.write("Written during sync");
    assert!(window.ui.request_quit(QuitReason::User) == QuitResponse::Defer);
    assert!(matches!(
        window.ui.state.phase,
        Phase::Working { close: true, .. }
    ));
    let done = work.run(&mut storage);
    assert!(matches!(done, Ok(None)));

    let handle = window.ui.state.handle.clone();
    handle.update(move |nesso, tx| nesso.handle(Event::Synced(storage, done), tx));
    window.wait(|nesso| matches!(nesso.phase, Phase::Closed));
    let storage = folder.open().unwrap();
    let projects = storage.document().list("project", &Fields::new()).unwrap();
    assert_eq!(projects[0].text("note"), Some("Written during sync"));
}

#[test]
fn two_windows_link_merge_and_receive_after_typing_stops() {
    let (first, second, shared) = (
        Folder::new("one"),
        Folder::new("two"),
        Folder::new("shared"),
    );
    fs::create_dir(&shared.0).unwrap();
    let mut one = Window::in_folder(&first);
    one.run("concept.create", json!({ "name": "First" }));
    choose(&mut one, &shared);
    one.wait(|nesso| sync::folder(nesso).is_some() && !nesso.sync.status.sending);

    let mut two = Window::in_folder(&second);
    two.run("concept.create", json!({ "name": "Second" }));
    choose(&mut two, &shared);
    two.wait(|nesso| matches!(nesso.question, Some(Question::SyncReplace { .. })));
    two.click("Add mine");
    two.wait(|nesso| {
        sync::folder(nesso).is_some()
            && nesso
                .document()
                .is_some_and(|doc| nesso_host::records(doc, "concept", None).len() == 2)
    });
    two.click("Close");
    let second = two
        .records("concept", None)
        .iter()
        .find(|it| it.text("name") == Some("Second"))
        .unwrap()
        .id
        .to_string();
    two.update(move |nesso| details::select(nesso, Some(second)));
    two.click_on("text-input", "Name");
    let typed_at = two.ui.clock();
    two.write("!");
    assert!(two.ui.state.details.editors()[0].focused);

    one.run("concept.create", json!({ "name": "Third" }));
    send(&mut one);
    one.wait(|nesso| !nesso.sync.status.sending);
    send(&mut two);
    let start = Instant::now();
    while !two.ui.state.sync.status.arrived {
        assert!(start.elapsed() < Duration::from_secs(20), "nothing arrived");
        thread::sleep(Duration::from_millis(5));
        two.ui.frame(0.0);
    }
    two.ui.frame(typed_at + 29.0 - two.ui.clock());
    assert_eq!(two.names("concept"), ["First", "Second"]);

    two.write("!");
    two.ui.frame(2.0);
    assert_eq!(two.names("concept"), ["First", "Second"]);

    two.ui.frame(29.0);
    two.wait(|nesso| !nesso.sync.status.arrived && nesso.details.concepts.len() == 3);
    assert_eq!(two.names("concept"), ["First", "Second!!", "Third"]);
    assert!(two.ui.state.details.editors()[0].focused);

    two.click("Settings");
    two.click_on("list-item", "Sync");
    two.click("Stop");
    two.wait(|nesso| sync::folder(nesso).is_none());
    assert!(two.shows("Shared folder: Choose folder", BUTTONS));
    assert_eq!(two.names("concept"), ["First", "Second!!", "Third"]);
    assert!(shared.0.read_dir().unwrap().next().is_some());
}
