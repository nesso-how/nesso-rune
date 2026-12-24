use super::*;
use crate::import::{Effect, Event, Phase as Import, step};
use rune::machine::{Attempt, Seq};

/// The first launch, with a backup to import. Returns its file too.
fn first_launch() -> (Window, PathBuf) {
    let window = Window::scene("first-launch");
    let file = crate::scenes::backup(window.ui.state.scene.as_ref().unwrap());
    (window, file)
}

fn wait(window: &mut Window, done: fn(&Import) -> bool) {
    window.wait(|nesso| done(&nesso.import.phase));
    window.frame();
}

fn wait_ready(window: &mut Window) {
    wait(window, |phase| matches!(phase, Import::Ready { .. }));
}

fn choose(window: &mut Window, file: &Path) {
    window.click_on("link", "Choose another file…");
    let file = Some(file.to_owned());
    window.ui.resolve_file_dialog(file).unwrap();
    window.frame();
}

fn is_empty(window: &Window) -> bool {
    window.names("project").is_empty() && window.names("concept").is_empty()
}

#[test]
fn the_latest_backup_is_imported_and_undone_whole() {
    let (mut window, _) = first_launch();
    window.click("Import from Nesso");
    wait_ready(&mut window);
    assert!(is_empty(&window), "it only shows what is there");
    window.click("Import");
    assert_eq!(window.names("project"), ["Photosynthesis", "Plants"]);
    assert_eq!(window.names("concept").len(), 3);
    assert_eq!(window.ui.state.explorer.open, None);
    window.click("Undo");
    assert!(is_empty(&window));
    assert_eq!(window.ui.state.import.toast, None);
}

#[test]
fn the_search_imports_next_to_what_is_there() {
    let (mut window, _) = first_launch();
    window.click("New project");
    window.write("Biology");
    window.press(Key::Enter);
    window.shortcut('k');
    window.write("import");
    window.press(Key::Enter);
    wait_ready(&mut window);
    // It keeps the keys from the document.
    window.shortcut('z');
    window.click("Import");
    let all = ["Biology", "Photosynthesis", "Plants"];
    assert_eq!(window.names("project"), all);
    assert_eq!(window.ui.state.explorer.open, None);
}

#[test]
fn the_toast_goes_away_with_time_or_with_another_change() {
    for change in [false, true] {
        let (mut window, _) = first_launch();
        window.click("Import from Nesso");
        wait_ready(&mut window);
        window.click("Import");
        assert!(window.ui.state.import.toast.is_some());
        if change {
            window.click("New group");
        } else {
            window.ui.frame(11.0);
            window.frame();
        }
        assert_eq!(window.ui.state.import.toast, None);
        assert_eq!(window.names("project").len(), 2);
    }
}

#[test]
fn without_a_backup_or_with_a_wrong_one_another_can_be_chosen() {
    let (mut window, file) = first_launch();
    let other = file.with_file_name("mine.json");
    fs::rename(&file, &other).unwrap();
    window.click("Import from Nesso");
    wait(&mut window, |phase| matches!(phase, Import::NotFound));
    fs::write(&file, "{}").unwrap();
    for wrong in [file.clone(), file.with_file_name("missing.json")] {
        choose(&mut window, &wrong);
        wait(&mut window, |phase| matches!(phase, Import::Failed(_)));
        // The button is off.
        window.click("Import");
        assert!(is_empty(&window));
    }
    choose(&mut window, &other);
    wait_ready(&mut window);
    window.click("Import");
    assert_eq!(window.names("project").len(), 2);
}

#[test]
fn a_refused_import_adds_nothing_and_says_why() {
    let (mut window, _) = first_launch();
    window.click("Import from Nesso");
    wait_ready(&mut window);
    let open = mem::replace(&mut window.ui.state.phase, Phase::Closing);
    window.click("Import");
    window.ui.state.phase = open;
    assert!(window.ui.state.refused.is_some());
    assert_eq!(window.ui.state.import.toast, None);
    assert!(is_empty(&window));
}

#[test]
fn a_late_answer_changes_nothing() {
    let (mut phase, mut attempts) = (Import::Closed, Seq::new());
    let mut read = |phase: &mut Import, event| -> Attempt {
        match step(phase, &mut attempts, event) {
            Effects::One(Effect::Read(attempt, _)) => attempt,
            _ => panic!("it doesn't read"),
        }
    };
    let latest = read(&mut phase, Event::Open);
    let chosen = read(&mut phase, Event::Choose("mine.json".into()));
    let mut seq = Seq::new();
    step(&mut phase, &mut seq, Event::Read(latest, Ok(None)));
    assert!(matches!(phase, Import::Reading { .. }));
    step(&mut phase, &mut seq, Event::Close);
    step(&mut phase, &mut seq, Event::Read(chosen, Ok(None)));
    assert!(matches!(phase, Import::Closed));
}

#[test]
fn a_map_looks_as_in_the_previous_nesso() {
    let (mut window, _) = first_launch();
    window.click("Import from Nesso");
    wait_ready(&mut window);
    window.click("Import");
    // Seen from the source, a positive bend goes to the right: down, for a target on the right.
    for (project, [source, target], bend) in [
        ("Photosynthesis", ["Light", "Sugar"], 0.4),
        ("Plants", ["Sugar", "Growth"], -0.4),
    ] {
        window.click(project);
        let [source, target, middle] = [source, target, "causes"].map(|name| window.place(name));
        // The boxes are 100 wide, so of the 300 between their centers the relation takes 200.
        let scale = (target.0 - source.0) / 300.0;
        assert!((target.1 - source.1).abs() < 1.0);
        let down = (middle.1 - source.1) / scale;
        assert!((down - 200.0 * bend).abs() < 1.0, "{project}: {down}");
    }
}
