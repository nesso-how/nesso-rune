//! Commands from a terminal, with the window open.

use super::{components::says, *};
use crate::agents::{Effect, Event as Asked, Phase as Request, step};
use crate::plugins;
use crate::scenes::ask;
use nesso_host::cli::{self, Access, Answer};
use rune::machine::Seq;
use thread::JoinHandle;

fn open(name: &str) -> (Folder, Window) {
    let folder = Folder::new(name);
    let mut window = Window::new();
    window.ui.state.open(Ok(folder.0.clone()), &Json::Null);
    window.wait_open();
    (folder, window)
}

/// As a terminal does.
fn terminal(folder: &Folder, args: &[&str]) -> JoinHandle<Answer> {
    let args = args.iter().map(|&arg| arg.to_owned()).collect();
    let folder = folder.0.clone();
    thread::spawn(move || {
        let plugins = plugins::none(Default::default(), Default::default());
        cli::run(
            args,
            "".as_bytes(),
            || Ok(folder),
            plugins,
            plugins::bundled(),
            crate::trial::run,
        )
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
    fn answer_to(&mut self, terminal: JoinHandle<Answer>) -> Answer {
        self.wait(|_| terminal.is_finished());
        terminal.join().unwrap()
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
                permissions: Permissions::All,
                visit: None,
            };
            plugins.run(command, params, &agent, storage).unwrap();
            details::show_changes(nesso);
        });
    }
}

fn asks(window: &Window) -> bool {
    says(window).contains("claude wants to use the document")
}

/// Runs a command that makes the window ask, and gives this answer.
fn say(window: &mut Window, folder: &Folder, args: &[&str], answer: &str) -> Answer {
    let command = terminal(folder, args);
    let start = Instant::now();
    while !asks(window) {
        assert!(start.elapsed() < Duration::from_secs(20), "it never asked");
        thread::sleep(Duration::from_millis(5));
        window.frame();
    }
    window.click(answer);
    let answer = window.answer_to(command);
    assert!(!asks(window));
    answer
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
    window.quit();

    // Reopened, it asks again. This choice lasts, also for the command that was waiting.
    let mut window = Window::new();
    window.ui.state.open(Ok(folder.0.clone()), &Json::Null);
    window.wait_open();
    let first = say(&mut window, &folder, CREATE, "Read only");
    for answer in [first, window.answer_to(terminal(&folder, CREATE))] {
        let error = answer.unwrap_err();
        assert!(error.contains("only read"), "{error}");
        assert!(!asks(&window));
    }
    assert_eq!(window.answer_to(terminal(&folder, READ)), Ok("0".into()));
    window.quit();
}

#[test]
fn a_command_that_waits_does_not_go_to_the_document_restored() {
    let (folder, mut window) = open("agent-restore");
    let path = folder.0.join("copy");
    let Phase::Open(storage) = &window.ui.state.phase else {
        panic!("it is open");
    };
    let outside = Folder::new("agent-restore-copy");
    fs::create_dir_all(&outside.0).unwrap();
    let copy = outside.0.join("copy.db");
    storage.save_copy(copy.clone()).recv().unwrap().unwrap();
    fs::rename(copy, &path).unwrap();
    let command = terminal(&folder, CREATE);
    window.wait(|nesso| !nesso.agents.requests.is_empty());
    window.frame();
    let backup = nesso_host::storage::Backup { path, date: 0 };
    window.update(|nesso| nesso.question = Some(Question::Restore(backup)));
    window.click("Restore");
    window.wait_open();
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
    assert_eq!(after(Asked::Answer(edit)), [Effect::Save(Access::Edit)]);
    // A second press, and an answer that can't be written: the person is asked again.
    assert_eq!(after(Asked::Answer(edit)), []);
    assert_eq!(after(Asked::Saved(false)), [Effect::Late('b')]);
    assert_eq!(after(Asked::Answer(edit)), [Effect::Save(Access::Edit)]);
    assert_eq!(after(Asked::Ask(first, 'c')), []);
    assert_eq!(after(Asked::Saved(true)), [Effect::Run('c', Access::Edit)]);
    // The person can take the permission away, and it asks again.
    assert_eq!(after(Asked::Ask(second, 'd')), []);
    assert_eq!(after(Asked::Answer(None)), [Effect::Refuse('d')]);
    assert_eq!(after(Asked::Ask(first, 'e')), [Effect::Refuse('e')]);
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
