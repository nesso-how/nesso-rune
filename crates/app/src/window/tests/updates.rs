use super::*;

/// An update asks when the person presses "Restart", and again once it can take the place of the
/// app.
#[test]
fn the_app_closes_for_an_update_and_comes_back_if_it_fails() {
    let folder = Folder::new("update");
    let mut window = Window::in_folder(&folder);
    window.click("New project");
    window.write("Biology");
    assert!(window.ui.request_quit(QuitReason::Update) == QuitResponse::Defer);
    window.wait(|nesso| matches!(nesso.phase, Phase::Closed));
    let storage = folder.open().unwrap();
    let projects = nesso_host::ordered(storage.document(), "project");
    assert_eq!(projects[0].text("name"), Some("Biology"));
    storage.close().map_err(|(_, error)| error).unwrap();
    assert!(window.ui.request_quit(QuitReason::Update) == QuitResponse::Quit);

    let handle = window.ui.state.handle.clone();
    let place = folder.0.clone();
    handle.update(move |nesso, tx| nesso.handle(Event::Reopen(place), tx));
    window.frame();
    window.wait_open();
    window.run("project.create", json!({ "name": "History" }));
    assert_eq!(window.names("project"), ["Biology", "History"]);
}
