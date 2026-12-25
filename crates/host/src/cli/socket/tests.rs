use super::*;
use crate::Sources;
use crate::cli::tests::{CODE, Terminal, plugin};
use rune_psychoscript::ScriptOptions;
use std::time::Instant;

const CREATE: &[&str] = &["concept", "create", "--name", "Sleep", "--as"];
const NAMES: &str = "nesso.list('concept').map((it) => it.fields.name)";

/// Long enough for anything expected, so that a mistake fails instead of hanging.
const SOON: Duration = Duration::from_secs(20);

/// The process that has the document open.
struct Window {
    storage: Storage,
    plugins: Plugins,
    arrivals: Receiver<(Waiting, Option<Access>)>,
}

impl Window {
    fn new(terminal: &Terminal) -> Self {
        let mut storage = terminal.0.open().unwrap();
        let mut plugins = Plugins::new(ScriptOptions::new(), |_, _, _, _| {}, "en", || 0);
        plugins.enable(plugin("tally", CODE), &mut storage).unwrap();
        let (arrived, arrivals) = channel();
        let arrived = move |waiting, access| drop(arrived.send((waiting, access)));
        listen(&terminal.0.0, arrived).unwrap();
        Self {
            storage,
            plugins,
            arrivals,
        }
    }

    fn next(&self) -> (Waiting, Option<Access>) {
        self.arrivals.recv_timeout(SOON).unwrap()
    }

    fn run(&mut self, waiting: Waiting, access: Option<Access>) -> Result<bool, Waiting> {
        waiting.run(access, &self.plugins, &mut self.storage)
    }

    fn concepts(&self) -> usize {
        let concepts = self.storage.document().list("concept", &Default::default());
        concepts.unwrap().len()
    }
}

/// Runs a command as a terminal does, while `window` does its part.
fn meanwhile(terminal: &Terminal, args: &[&str], window: impl FnOnce()) -> Result<Answer, Error> {
    thread::scope(|scope| {
        let command = scope.spawn(|| terminal.answer(args, "", plugin("tally", CODE)));
        window();
        command.join().unwrap()
    })
}

#[test]
fn a_change_is_made_in_the_window_and_answered_once_saved() {
    let terminal = Terminal::new();
    // One that is gone leaves its socket.
    drop(UnixListener::bind(path(&terminal.0.0)).unwrap());
    let mut window = Window::new(&terminal);
    let mode = fs::metadata(path(&terminal.0.0)).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);

    for args in [
        &["tally", "test", "--as", "claude"][..],
        &[CREATE, &["claude"]].concat(),
    ] {
        let answer = meanwhile(&terminal, args, || {
            let (waiting, access) = window.next();
            assert_eq!((waiting.agent(), access), ("claude", Some(Access::Edit)));
            assert!(window.run(waiting, access).unwrap());
        });
        assert!(answer.unwrap().is_ok(), "{args:?}");
        let step = window.storage.document().next_undo().unwrap();
        assert_eq!(step.author, nesso_core::Author::Agent("claude".into()));
    }
    let answer = meanwhile(&terminal, &["run", "-e", NAMES, "--as", "reader"], || {
        let (waiting, access) = window.next();
        assert!(!window.run(waiting, access).unwrap());
    });
    assert_eq!(answer, Ok(Ok(r#"["Sleep"]"#.into())));
}

#[test]
fn the_terminal_reads_and_prints_the_files_of_a_command() {
    let nesso = json!({ "id": "copy", "api": "0.1", "label": "Copy", "commands": { "file": {
        "label": "Copy",
        "params": { "of": { "type": "file", "extensions": ["txt"] } },
        "returns": "file"
    } } });
    let package = json!({ "name": "nesso-plugin-copy", "nesso": nesso }).to_string();
    let code =
        "exports.commands = { file: ({ of }) => ({ name: 'copy.txt', contents: of + '!' }) }";
    let copy = Sources::single(code).with("package.json", package);
    let terminal = Terminal::new();
    let mut window = Window::new(&terminal);
    let Window {
        plugins, storage, ..
    } = &mut window;
    plugins.enable(copy.clone(), storage).unwrap();
    let path = terminal.0.0.join("--it's.txt");
    fs::write(&path, "\"One\"\n--as two").unwrap();
    let path = path.to_str().unwrap();
    for args in [&["--of", path][..], &[&format!("--of={path}")]] {
        let args = [&["copy", "file", "--as", "claude"], args].concat();
        let answer = thread::scope(|scope| {
            let command = scope.spawn(|| terminal.answer(&args, "", copy.clone()));
            let (waiting, access) = window.next();
            assert!(!window.run(waiting, access).unwrap());
            command.join().unwrap()
        });
        assert_eq!(answer, Ok(Ok("\"One\"\n--as two!".into())));
    }
    // It never gets to the window.
    let missing = ["copy", "file", "--of", "/none.txt"];
    let error = terminal.answer(&missing, "", copy).unwrap_err();
    assert!(
        error.message.starts_with("Can't read /none.txt: "),
        "{error}"
    );
}

#[test]
fn a_change_that_is_not_on_disk_says_so() {
    let terminal = Terminal::new();
    let mut window = Window::new(&terminal);
    window.storage.settle();
    window.storage.limit(0);
    let long = format!(
        "nesso.run('concept.create', {{ name: 'Sleep', note: 'a'.repeat({}) }})",
        90_000
    );
    let answer = meanwhile(&terminal, &["run", "-e", &long, "--as", "claude"], || {
        let (waiting, access) = window.next();
        assert!(window.run(waiting, access).unwrap());
    });
    let error = answer.unwrap().unwrap_err();
    assert!(error.contains("don't make it again"), "{error}");
    window.storage.limit(10_000);
}

#[test]
fn a_command_waits_for_the_first_permission_only() {
    let terminal = Terminal::new();
    let mut window = Window::new(&terminal);
    let args = [CREATE, &["gpt"]].concat();
    let refused = |answer: Result<Answer, Error>, says: &str| {
        let error = answer.unwrap().unwrap_err();
        let denied = error.contains("permission-denied") && error.contains(says);
        assert!(denied && !error.contains("settings"), "{error}");
    };
    // It comes back whole, and runs with what the person gives.
    let mut ask = |given| {
        meanwhile(&terminal, &args, || {
            let (waiting, access) = window.next();
            assert_eq!(access, None);
            let waiting = window.run(waiting, access).unwrap_err();
            assert_eq!(window.concepts(), 0);
            let changed = window.run(waiting, Some(given)).unwrap();
            assert_eq!(changed, given == Access::Edit);
        })
    };
    refused(ask(Access::Read), "only read");
    assert!(ask(Access::Edit).unwrap().is_ok());
    assert_eq!(window.concepts(), 1);
    for (reply, says) in [
        (Waiting::late as fn(_), "ask them to answer in Nesso"),
        (Waiting::refused, "can't use the document"),
    ] {
        let answer = meanwhile(&terminal, &args, || reply(window.next().0));
        refused(answer, says);
    }
    // Who can only read isn't asked about again.
    let args = [CREATE, &["reader"]].concat();
    let answer = meanwhile(&terminal, &args, || {
        let (waiting, access) = window.next();
        assert!(!window.run(waiting, access).unwrap());
    });
    refused(answer, "only read");
    // Nobody is asked about a name that can't be an agent's.
    let answer = meanwhile(&terminal, &["run", "-e", "1", "--as", "tally"], || {
        let (waiting, access) = window.next();
        assert!(!window.run(waiting, access).unwrap());
    });
    assert!(answer.unwrap().unwrap_err().contains("name of a plugin"));
}

#[test]
fn code_is_never_a_flag_and_help_never_reaches_the_window() {
    let terminal = Terminal::new();
    let mut window = Window::new(&terminal);
    for code in ["--help", "--as", "--as=gpt"] {
        let mut command = |args: &[&str], input| {
            thread::scope(|scope| {
                let command = scope.spawn(|| terminal.answer(args, input, plugin("tally", CODE)));
                let (waiting, access) = window.next();
                assert_eq!(waiting.agent(), "claude");
                assert_eq!(waiting.request.asked, Asked::Script(code.into()));
                window.run(waiting, access).unwrap();
                assert!(command.join().unwrap().unwrap().is_err());
            })
        };
        command(&["run", "--as", "claude"], code);
        command(&["run", "-e", code, "--as", "claude"], "");
        command(&["run", "--as", "claude", "-e", code], "");
    }
    for line in [json!(["help"]), json!(["run", "--help"]), json!([])] {
        let mut stream = UnixStream::connect(path(&terminal.0.0)).unwrap();
        stream.write_all(format!("{line}\n").as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.contains("run nesso help in a terminal"), "{answer}");
    }
    assert!(window.arrivals.try_recv().is_err());
}

#[test]
fn a_command_that_was_not_done_is_tried_again() {
    let terminal = Terminal::new();
    let mut window = Window::new(&terminal);
    let args = [CREATE, &["claude"]].concat();
    let answer = meanwhile(&terminal, &args, || {
        drop(window.next());
        let (waiting, access) = window.next();
        assert!(window.run(waiting, access).unwrap());
    });
    assert!(answer.unwrap().is_ok());
    assert_eq!(window.concepts(), 1);
}

#[test]
fn nothing_changes_for_a_terminal_that_is_gone() {
    let terminal = Terminal::new();
    let mut window = Window::new(&terminal);
    let mut stream = UnixStream::connect(path(&terminal.0.0)).unwrap();
    let line = json!([CREATE, &["claude"]].concat());
    stream.write_all(format!("{line}\n").as_bytes()).unwrap();
    let (waiting, access) = window.next();
    drop(stream);
    assert!(!window.run(waiting, access).unwrap());
    assert_eq!(window.concepts(), 0);
}

#[test]
fn a_window_that_ends_during_a_change_leaves_a_doubt() {
    let terminal = Terminal::new();
    let listener = UnixListener::bind(path(&terminal.0.0)).unwrap();
    let args = [CREATE, &["claude"]].concat();
    let answer = meanwhile(&terminal, &args, || {
        let (stream, _) = listener.accept().unwrap();
        BufReader::new(&stream)
            .read_line(&mut String::new())
            .unwrap();
        (&stream).write_all(b" ").unwrap();
    });
    let error = answer.unwrap_err();
    assert_eq!(error.code, ErrorCode::WindowClosed);
    assert!(error.message.contains("check whether"), "{error}");
}

#[test]
fn who_finds_the_document_in_use_waits_for_it() {
    let terminal = Terminal::new();
    let storage = terminal.0.open().unwrap();
    let start = Instant::now();
    let answer = meanwhile(&terminal, &["run", "-e", NAMES, "--as", "reader"], || {
        thread::sleep(Duration::from_millis(200));
        drop(storage);
    });
    assert_eq!(answer, Ok(Ok("[]".into())));
    assert!(start.elapsed() >= Duration::from_millis(200));
}
