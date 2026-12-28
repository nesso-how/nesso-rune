//! Commands from a terminal, with the window open.

use super::{components::says, *};
#[cfg(target_os = "macos")]
use crate::agents::Link;
use crate::agents::{Effect, Event as Asked, Phase as Request, on_event, step};
use crate::plugins;
use crate::scenes::ask;
use nesso_host::cli::{self, Access, Answer};
use rune::machine::Seq;
use thread::JoinHandle;

fn open(name: &str) -> (Folder, Window) {
    let folder = Folder::new(name);
    let window = Window::in_folder(&folder);
    (folder, window)
}

/// As a terminal does.
pub(super) fn terminal(folder: &Folder, args: &[&str]) -> JoinHandle<Answer> {
    let args = args.iter().map(|&arg| arg.to_owned()).collect();
    let folder = folder.0.clone();
    thread::spawn(move || {
        let study = std::env::var_os("NESSO_SOCKET_STUDY").is_some();
        if study {
            eprintln!(
                "terminal thread {:?}: invoking CLI in {folder:?}",
                thread::current().id()
            );
        }
        let plugins = plugins::none(Default::default(), Default::default());
        let answer = cli::run(
            args,
            "".as_bytes(),
            || Ok(folder),
            plugins,
            plugins::bundled(),
            plugins::theme_files(),
            crate::trial::run,
        );
        if study {
            eprintln!("terminal thread {:?}: CLI returned", thread::current().id());
        }
        answer
    })
}

const CREATE: &[&str] = &["concept", "create", "--name", "Sleep", "--as", "claude"];
const READ: &[&str] = &[
    "run",
    "-e",
    "nesso.list('concept').length",
    "--as",
    "claude",
];

impl Window {
    pub(super) fn answer_to(&mut self, terminal: JoinHandle<Answer>) -> Answer {
        self.wait(|_| terminal.is_finished());
        terminal.join().unwrap()
    }

    /// Goes back to a copy of the document as it is now.
    pub(super) fn restore(&mut self, folder: &Folder, name: &str) {
        let path = folder.0.join("copy");
        let Phase::Open(storage) = &self.ui.state.phase else {
            panic!("it is open");
        };
        let outside = Folder::made(name);
        let copy = outside.0.join("copy.db");
        storage.save_copy(copy.clone()).recv().unwrap().unwrap();
        fs::rename(copy, &path).unwrap();
        let backup = nesso_host::storage::Backup { path, date: 0 };
        self.update(|nesso| nesso.question = Some(Question::Restore(backup)));
        self.click("Restore");
        self.wait_open();
    }

    /// Something else than what the person is doing.
    fn agent(&mut self, command: &'static str, params: Json) {
        self.update(move |nesso| {
            let plugins = nesso.plugins.clone();
            let Phase::Open(storage) = &mut nesso.phase else {
                panic!("it isn't open")
            };
            let agent = Caller {
                author: Author::Agent("claude".into()),
                ..person()
            };
            plugins.run(command, params, &agent, storage).unwrap();
            nesso.show_changes();
        });
    }
}

fn asks(window: &Window) -> bool {
    let said = says(window);
    [
        "claude wants to use the document",
        "claude wants to edit too",
    ]
    .iter()
    .any(|it| said.contains(it))
}

/// Runs a command that makes the window ask, and gives this answer.
#[track_caller]
fn say(window: &mut Window, folder: &Folder, args: &[&str], answer: &str) -> Answer {
    let command = terminal(folder, args);
    let start = Instant::now();
    while !asks(window) {
        assert!(start.elapsed() < Duration::from_secs(20), "it never asked");
        thread::sleep(Duration::from_millis(5));
        window.frame();
    }
    window.click(answer);
    if std::env::var_os("NESSO_SOCKET_STUDY").is_some() {
        eprintln!(
            "window test {}: clicked {answer:?} in {:?}",
            std::panic::Location::caller(),
            folder.0
        );
    }
    assert!(!asks(window), "{answer:?} didn't dismiss the request");
    window.answer_to(command)
}

#[test]
fn an_agent_edits_once_the_person_lets_it() {
    let (folder, mut window) = open("agent-edits");
    say(&mut window, &folder, CREATE, "Read and edit").unwrap();
    assert_eq!(window.names("concept"), ["Sleep"]);
    // From now on without asking.
    window.answer_to(terminal(&folder, CREATE)).unwrap();
    assert_eq!(window.count("concept"), 2);
    window.shortcut('z');
    window.shortcut('z');
    assert_eq!(window.count("concept"), 0);
    window.quit();
}

#[test]
fn read_only_and_a_refusal_are_not_asked_again() {
    let (folder, mut window) = open("agent-refused");
    let first = say(&mut window, &folder, READ, "Refuse");
    for answer in [first, window.answer_to(terminal(&folder, READ))] {
        let error = answer.unwrap_err();
        assert!(error.contains("can't use the document"), "{error}");
        assert!(!asks(&window));
    }
    // The settings can let it in all the same.
    window.click("Settings");
    window.click_on("list-item", "Agents");
    window.wait(|nesso| nesso.agents.shown.is_some());
    window.frame();
    window.click_on("combo-box", "Permission of claude");
    window.click_on("list-box-option", "Read only");
    window.wait(|nesso| matches!(nesso.agents.requests[0].1, Request::Quiet));
    assert_eq!(window.answer_to(terminal(&folder, READ)), Ok("0".into()));
    window.click("Remove claude");
    window.wait(|nesso| matches!(nesso.agents.requests[0].1, Request::Quiet));
    window.quit();

    // Reopened, it asks again. This choice lasts, also for the command that was waiting. Only
    // another one asks to edit too.
    let mut window = Window::in_folder(&folder);
    let first = say(&mut window, &folder, CREATE, "Read only");
    let second = say(&mut window, &folder, CREATE, "Refuse");
    for answer in [first, second, window.answer_to(terminal(&folder, CREATE))] {
        let error = answer.unwrap_err();
        assert!(error.contains("only read"), "{error}");
        assert!(!asks(&window));
    }
    assert_eq!(window.answer_to(terminal(&folder, READ)), Ok("0".into()));
    window.quit();

    let mut window = Window::in_folder(&folder);
    say(&mut window, &folder, CREATE, "Allow").unwrap();
    window.answer_to(terminal(&folder, CREATE)).unwrap();
    assert_eq!(window.count("concept"), 2);
    window.quit();
}

#[test]
fn an_agent_knows_what_the_person_has_open_and_selected() {
    let folder = Folder::made("agent-window");
    let agents = json!({ "agents": { "claude": "edit", "reader": "read" } });
    fs::write(folder.0.join("settings.json"), agents.to_string()).unwrap();
    let mut window = Window::in_folder(&folder);
    let ask = &["window", "--as", "reader"];
    let nothing = window.answer_to(terminal(&folder, ask)).unwrap();
    assert_eq!(nothing, r#"{"project":null,"selected":[]}"#);
    let mut make = |args: &[&str]| {
        let args = [args, &["--as", "claude"]].concat();
        let made = window.answer_to(terminal(&folder, &args)).unwrap();
        let made: Json = serde_json::from_str(&made).unwrap();
        made["id"].as_str().unwrap().to_owned()
    };
    let project = make(&["project", "create", "--name", "Rest"]);
    let concept = make(&[
        "concept",
        "create",
        "--name",
        "Sleep",
        "--project",
        &project,
    ]);
    let (open, selected) = (project.clone(), concept.clone());
    window.update(|nesso| details::go(nesso, Some(open), [selected]));
    let answer = window.answer_to(terminal(&folder, ask)).unwrap();
    let expected = json!({
        "project": { "id": project, "name": "Rest" },
        "selected": [{ "id": concept, "type": "concept", "name": "Sleep" }],
    });
    assert_eq!(serde_json::from_str::<Json>(&answer).unwrap(), expected);
    window.quit();
}

#[test]
fn a_command_that_waits_does_not_go_to_the_document_restored() {
    let (folder, mut window) = open("agent-restore");
    let command = terminal(&folder, CREATE);
    window.wait(|nesso| !nesso.agents.requests.is_empty());
    window.restore(&folder, "agent-restore-copy");
    window.answer_to(command).unwrap_err();
    window.click("Read and edit");
    window.answer_to(terminal(&folder, CREATE)).unwrap();
    assert_eq!(window.count("concept"), 1);
    window.quit();
}

#[test]
fn a_double_click_does_not_answer_the_next_request() {
    let mut window = Window::scene("agent");
    window.update(|nesso| {
        let request = ("gpt".into(), Request::Asked(Vec::new()));
        nesso.agents.requests.push(request);
    });
    let next = |window: &Window| says(window).contains("gpt wants to use the document");
    let at = window.find("Refuse", BUTTONS);
    // Each click takes 0.4 seconds of the window's clock.
    window.click_at(at);
    assert!(next(&window));
    window.click_at(at);
    assert!(next(&window));
    window.click_at(at);
    assert!(!next(&window));
}

#[test]
fn a_request_stays_until_the_person_answers() {
    let mut attempts = Seq::default();
    let [first, second] = [(); 2].map(|()| attempts.next());
    let edit = Some(Access::Edit);
    let mut request = Request::Quiet;
    let mut after = |event| step(&mut request, event).into_iter().collect::<Vec<_>>();
    assert_eq!(after(Asked::Ask(first, 'a')), []);
    assert_eq!(after(Asked::Ask(second, 'b')), []);
    assert_eq!(after(Asked::GiveUp(first)), [Effect::Late('a')]);
    assert_eq!(after(Asked::GiveUp(first)), []);
    assert_eq!(after(Asked::Answer(edit)), [Effect::Save(edit)]);
    // A second press, and an answer that can't be written: the next try asks again.
    assert_eq!(after(Asked::Answer(edit)), []);
    assert_eq!(after(Asked::Saved(edit, false)), [Effect::Unsaved('b')]);
    assert_eq!(after(Asked::Answer(None)), []);
    assert_eq!(after(Asked::Ask(second, 'b')), []);
    assert_eq!(after(Asked::Answer(edit)), [Effect::Save(edit)]);
    assert_eq!(after(Asked::Ask(first, 'c')), []);
    assert_eq!(
        after(Asked::Saved(edit, true)),
        [
            Effect::Run('b', Access::Edit),
            Effect::Run('c', Access::Edit)
        ]
    );
    // The person can take the permission away, and it asks again.
    assert_eq!(after(Asked::Ask(second, 'd')), []);
    assert_eq!(after(Asked::Answer(None)), [Effect::Refuse('d')]);
    assert_eq!(after(Asked::Ask(first, 'e')), [Effect::Refuse('e')]);
}

#[test]
fn what_the_person_last_chose_in_the_settings_wins() {
    let attempt = Seq::default().next();
    let (read, edit) = (Some(Access::Read), Some(Access::Edit));
    let mut request = Request::Quiet;
    let mut after = |event| step(&mut request, event).into_iter().collect::<Vec<_>>();
    assert_eq!(after(Asked::Choose(read)), [Effect::Save(read)]);
    assert_eq!(after(Asked::Saved(read, true)), []);
    // It asks again only at its next try.
    assert_eq!(after(Asked::Choose(None)), [Effect::Save(None)]);
    assert_eq!(after(Asked::Saved(None, true)), []);
    assert_eq!(after(Asked::Answer(edit)), []);

    // Forgotten while the answer to its request is being written, which then never runs it.
    assert_eq!(after(Asked::Ask(attempt, 'a')), []);
    assert_eq!(after(Asked::Answer(edit)), [Effect::Save(edit)]);
    assert_eq!(after(Asked::Choose(read)), []);
    assert_eq!(after(Asked::Choose(None)), []);
    assert_eq!(after(Asked::Saved(edit, true)), [Effect::Save(None)]);
    assert_eq!(after(Asked::Saved(None, true)), [Effect::Late('a')]);
    assert_eq!(after(Asked::Choose(None)), [Effect::Save(None)]);
    assert_eq!(after(Asked::Saved(None, true)), []);

    // One refused can be forgotten too.
    assert_eq!(after(Asked::Ask(attempt, 'b')), []);
    assert_eq!(after(Asked::Answer(None)), [Effect::Refuse('b')]);
    assert_eq!(after(Asked::Choose(None)), [Effect::Save(None)]);
    assert_eq!(after(Asked::Saved(None, true)), []);
    assert_eq!(after(Asked::Ask(attempt, 'c')), []);
    assert_eq!(after(Asked::Choose(edit)), [Effect::Save(edit)]);
    assert_eq!(after(Asked::Choose(read)), []);
    assert_eq!(after(Asked::Saved(edit, true)), [Effect::Save(read)]);
    let run = Effect::Run('c', Access::Read);
    assert_eq!(after(Asked::Saved(read, true)), [run]);
}

#[test]
fn a_permission_changed_in_the_settings_counts_from_the_next_command() {
    let (folder, mut window) = open("agent-settings");
    // Another mistake doesn't keep the person from taking a permission away.
    let settings = json!({ "theme": 7, "agents": { "gpt": "all" } });
    fs::write(folder.0.join("settings.json"), settings.to_string()).unwrap();
    window.click("Settings");
    window.click_on("list-item", "Agents");
    let shows = |window: &mut Window, expected: &[(&str, Option<Access>)]| {
        window.wait(|nesso| {
            let shown = nesso.agents.shown.as_ref();
            let agents = shown.and_then(|shown| shown.agents.as_ref().ok());
            let expected = expected.iter().map(|(name, it)| ((*name).to_owned(), *it));
            agents == Some(&expected.collect())
        });
        window.frame();
    };
    shows(&mut window, &[("gpt", None)]);
    say(&mut window, &folder, CREATE, "Read and edit").unwrap();
    let edit = Some(Access::Edit);
    shows(&mut window, &[("claude", edit), ("gpt", None)]);

    window.click_on("combo-box", "Permission of claude");
    window.click_on("list-box-option", "Read only");
    shows(
        &mut window,
        &[("claude", Some(Access::Read)), ("gpt", None)],
    );
    let error = say(&mut window, &folder, CREATE, "Refuse").unwrap_err();
    assert!(error.contains("only read"), "{error}");

    window.click("Remove gpt");
    shows(&mut window, &[("claude", Some(Access::Read))]);
    window.click("Remove claude");
    shows(&mut window, &[]);
    say(&mut window, &folder, READ, "Read only").unwrap();
    shows(&mut window, &[("claude", Some(Access::Read))]);
    window.quit();
}

#[test]
fn a_permission_being_taken_away_counts_no_more() {
    let (folder, mut window) = open("agent-forgotten");
    say(&mut window, &folder, CREATE, "Read and edit").unwrap();
    // It is still on disk, as while that is being written.
    let requests = &mut window.ui.state.agents.requests;
    requests[0].1 = Request::Saving(None, Vec::new());
    let command = terminal(&folder, CREATE);
    window.wait(|nesso| {
        let request = &nesso.agents.requests[0].1;
        matches!(request, Request::Saving(None, waiting) if waiting.len() == 1)
    });
    let handle = window.ui.state.handle.clone();
    handle.update(|nesso, tx| on_event(nesso, "claude", Asked::Saved(None, true), tx));
    let error = window.answer_to(command).unwrap_err();
    assert!(error.contains("hasn't answered yet"), "{error}");
    assert_eq!(window.count("concept"), 1);
    window.quit();
}

/// In the folder of the scene, never where the terminal of the person looks.
#[cfg(target_os = "macos")]
#[test]
fn the_command_is_installed_and_removed() {
    let mut window = Window::scene("settings-agents-none");
    let path = window.ui.state.data_folder().join("bin/nesso");
    let shows = |window: &mut Window, expected: fn(&Link) -> bool| {
        window.wait(|nesso| {
            let shown = nesso.agents.shown.as_ref().unwrap();
            matches!(&shown.link, Some((_, Ok(link))) if expected(link))
        });
        window.frame();
    };
    // Something else is there, until the person takes it away.
    fs::create_dir_all(&path).unwrap();
    window.click_on("list-item", "Agents");
    shows(&mut window, |link| matches!(link, Link::Foreign(None)));
    fs::remove_dir(&path).unwrap();
    window.click("The nesso command in the terminal: Retry");
    shows(&mut window, |link| matches!(link, Link::Missing));
    window.click("The nesso command in the terminal: Install");
    window.wait(|nesso| !nesso.agents.linking);
    let program = fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
    assert_eq!(fs::read_link(&path).unwrap(), program);
    let remove = "The nesso command in the terminal: Remove";
    shows(&mut window, |link| matches!(link, Link::Here(_)));
    window.click(remove);
    window.wait(|nesso| !nesso.agents.linking);
    assert!(fs::read_link(&path).is_err());
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn what_the_person_writes_stays_when_an_agent_changes_something() {
    type Start = fn(&mut Window);
    let fields: [(&str, &str, Start); 3] = [
        ("concept", "in the panel", |w| {
            w.click_on("text-input", "Name");
            w.shortcut('a');
        }),
        ("hidden-details", "on the map", |w| {
            let at = w.place("Working memory");
            w.click_at(at);
            w.click_at(at);
        }),
        ("explorer", "in the Explorer", |w| w.click("New project")),
    ];
    for (scene, place, start) in fields {
        let mut window = Window::scene(scene);
        start(&mut window);
        window.write("Caf");
        window.compose("é");
        window.agent("project.create", json!({ "name": "Biology" }));
        // Nor does its request take the keyboard.
        window.update(ask);
        assert!(asks(&window));
        window.ui.ime(rune::Ime::Commit("é".into()));
        window.write("s");
        window.press(Key::Enter);
        let names = [window.names("concept"), window.names("project")].concat();
        assert!(names.contains(&"Cafés".into()), "{place}: {names:?}");
        assert!(names.contains(&"Biology".into()));
    }
}

#[test]
fn what_an_agent_changes_shows_in_the_panel() {
    let mut window = Window::scene("concept");
    let id = window.ui.state.details.selected[0].clone();
    let params = json!({ "id": id, "name": "Rest", "note": "By an agent" });
    window.agent("concept.update", params);
    // On top of it, not of what was there before.
    window.click_on("text-input", "Name");
    window.write("s");
    window.click_on("multiline-text-input", "Note");
    window.write("!");
    assert_eq!(window.selected(), Some("Rests"));
    assert!(notes(&window).contains(&"By an agent!".into()));
    window.agent("concept.delete", json!({ "id": id }));
    assert!(window.ui.state.details.selected.is_empty());
    assert_eq!(window.ui.state.refused, None);
}
