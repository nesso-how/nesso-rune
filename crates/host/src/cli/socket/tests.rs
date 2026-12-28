use super::*;
use crate::cli::tests::{CODE, Terminal, plugin};
use crate::storage::tests::Folder;
use crate::{Agreed, Sources};
use nesso_core::Types;
use rune_psychoscript::ScriptOptions;
use std::{
    process::{Child, Command, Stdio},
    time::Instant,
};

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
        listen(&terminal.0.0, || vec![plugin("tally", CODE)], arrived).unwrap();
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
        let screen = Screen {
            project: None,
            selected: &[],
        };
        waiting.run(access, &screen, &self.plugins, &mut self.storage)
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
fn a_reply_is_complete_even_if_the_window_keeps_the_socket_open() {
    let folder = Folder::new();
    let listener = UnixListener::bind(path(&folder.0)).unwrap();
    let request = Request::read(vec!["window".into(), "--as=claude".into()], io::empty()).unwrap();
    let data = folder.0.clone();
    let (done, answer) = channel();
    let terminal = thread::spawn(move || drop(done.send(ask(&data, &request))));
    let (mut stream, _) = listener.accept().unwrap();
    BufReader::new(&stream)
        .read_line(&mut String::new())
        .unwrap();
    stream.write_all(b" {\"ok\":\"one\\n").unwrap();
    // Let Windows poll again while only the first part of the reply is available.
    thread::sleep(Duration::from_millis(100));
    stream.write_all(b"two\"}\n").unwrap();
    assert_eq!(
        answer.recv_timeout(SOON).expect("a reply before EOF"),
        Ok(Some(Ok("one\ntwo".into())))
    );
    terminal.join().unwrap();
}

#[test]
#[ignore = "run in another process by the socket test"]
fn owns_a_socket() {
    let path = std::env::var_os("NESSO_TEST_SOCKET").unwrap();
    let _listener = UnixListener::bind(path).unwrap();
    println!("\nsocket is listening");
    // Keep the socket until the parent kills us, or exits and closes the pipe.
    io::stdin().read_line(&mut String::new()).unwrap();
}

fn socket_owner(socket: &Path) -> Child {
    let mut owner = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "--nocapture",
            "cli::socket::tests::owns_a_socket",
        ])
        .env("NESSO_TEST_SOCKET", socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let ready = BufReader::new(owner.stdout.take().unwrap())
        .lines()
        .any(|line| line.unwrap() == "socket is listening");
    assert!(ready);
    owner
}

#[cfg(windows)]
#[test]
fn connecting_requires_write_access_to_the_socket() {
    let folder = Folder::new();
    // Deny writing to files that inherit this ACE, including for the test account.
    let acl = Command::new("icacls")
        .arg(&folder.0)
        .args(["/deny", "*S-1-1-0:(OI)(IO)(WD)"])
        .output()
        .unwrap();
    assert!(acl.status.success(), "{acl:?}");
    let socket = path(&folder.0);
    let mut owner = socket_owner(&socket);
    let connection = UnixStream::connect(&socket);
    owner.kill().unwrap();
    owner.wait().unwrap();
    let error = connection.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
}

#[test]
fn a_change_is_made_in_the_window_and_answered_once_saved() {
    let terminal = Terminal::new();
    // A window that crashes leaves its socket.
    let socket = path(&terminal.0.0);
    let mut previous = socket_owner(&socket);
    previous.kill().unwrap();
    previous.wait().unwrap();
    assert!(fs::symlink_metadata(&socket).is_ok());
    let mut window = Window::new(&terminal);
    #[cfg(unix)]
    {
        let mode = fs::metadata(&socket).unwrap().permissions();
        assert_eq!(mode.mode() & 0o777, 0o600);
    }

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
    let missing = terminal.0.0.join("missing.txt");
    let args = ["copy", "file", "--of", missing.to_str().unwrap()];
    let error = terminal.answer(&args, "", copy).unwrap_err();
    assert!(
        error
            .message
            .starts_with(&format!("Can't read {}: ", display_path(&missing))),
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
    // It comes back whole, until the person gives enough.
    let answer = meanwhile(&terminal, &args, || {
        let (mut waiting, access) = window.next();
        assert_eq!(access, None);
        for access in [None, Some(Access::Read)] {
            waiting = window.run(waiting, access).unwrap_err();
            assert_eq!(window.concepts(), 0);
        }
        assert!(window.run(waiting, Some(Access::Edit)).unwrap());
    });
    assert!(answer.unwrap().is_ok());
    assert_eq!(window.concepts(), 1);
    for (reply, says) in [
        (
            (|it| it.late(false)) as fn(Waiting),
            "whether gpt can use the document",
        ),
        (|it| it.late(true), "whether gpt can edit the document"),
        (|it| it.refused(false), "can't use the document"),
        (|it| it.refused(true), "Agents page"),
        (Waiting::read_only, "then asks them whether gpt can edit"),
        (Waiting::unsaved, "couldn't save"),
    ] {
        let answer = meanwhile(&terminal, &args, || reply(window.next().0));
        refused(answer, says);
    }
    // Nobody is asked about a name that can't be an agent's.
    let answer = meanwhile(&terminal, &["run", "-e", "1", "--as", "tally"], || {
        let (waiting, access) = window.next();
        assert!(!window.run(waiting, access).unwrap());
    });
    assert!(answer.unwrap().unwrap_err().contains("name of a plugin"));
}

fn write(folder: &Folder, plugin: &Sources) {
    for path in plugin.paths() {
        fs::write(folder.0.join(path), plugin.get(path).unwrap()).unwrap();
    }
}

/// A window that asks the person nothing: what they agreed to is in `choices`.
#[test]
fn a_plugin_is_loaded_from_its_folder_once_the_person_agrees() {
    let terminal = Terminal::new();
    let folder = Folder::new();
    let files = plugin("plan", CODE);
    write(&folder, &files);
    let real = fs::canonicalize(&folder.0).unwrap();
    let mut window = Window::new(&terminal);
    let mut choices = Choices::default();
    let at = folder.0.to_str().unwrap();
    let dev = ["plugin", "dev", at, "--as", "claude"];
    let mut load = |choices: &Choices, expected: Option<bool>| {
        let answer = meanwhile(&terminal, &dev, || {
            let (waiting, access) = window.next();
            assert!(waiting.about_folder(None, &window.plugins).is_none());
            let read = Some(Access::Read);
            assert!(waiting.about_folder(read, &window.plugins).is_none());
            let about = waiting.about_folder(access, &window.plugins);
            let Some(AboutFolder::Load(plan)) = about else {
                panic!("it is about a plugin to load")
            };
            assert_eq!((&*plan.id, &plan.wants.folder), ("plan", &real));
            let Window {
                plugins, storage, ..
            } = &mut window;
            match waiting.load(&plan, choices, plugins, storage) {
                Ok(loaded) => assert_eq!(Some(loaded), expected),
                Err(waiting) => {
                    assert_eq!(expected, None);
                    waiting.not_agreed(true);
                }
            }
        });
        (answer.unwrap(), window.plugins.has("plan"))
    };
    let (answer, there) = load(&choices, None);
    let error = answer.unwrap_err();
    assert!(error.contains("permission-denied") && error.contains("decided not to load"));
    assert!(!there);

    let agreed = Candidate::read(&real, []).unwrap().wants;
    let more = Agreed {
        write: Types::These(Default::default()),
        ..agreed.clone()
    };
    choices.folders.insert("plan".into(), more);
    assert!(!load(&choices, None).1);
    choices.folders.insert("plan".into(), agreed);
    choices.off.insert("plan".into());
    let (answer, there) = load(&choices, Some(false));
    assert!(answer.unwrap_err().contains("plugin-off") && !there);
    choices.off.clear();
    let (answer, there) = load(&choices, Some(true));
    assert!(answer.unwrap().contains("now has plan") && there);

    // Those refused before they get to the window. The names are of an agent in the settings, and of
    // the one that asks.
    let missing = folder.0.join("missing");
    let not_there = format!("Can't use {}: ", display_path(&missing));
    for (at, id, agent, says) in [
        (at, "tally", "claude", "already has a plugin called tally"),
        (at, "reader", "claude", "is the name of an agent"),
        (at, "gpt", "gpt", "is the name of an agent"),
        (missing.to_str().unwrap(), "plan", "claude", &not_there),
    ] {
        write(&folder, &plugin(id, CODE));
        let dev = ["plugin", "dev", at, "--as", agent];
        let answer = thread::scope(|scope| {
            let command = scope.spawn(|| terminal.answer(&dev, "", files.clone()));
            // One that gets there is answered, or this would wait forever.
            while !command.is_finished() {
                let arrived = window.arrivals.recv_timeout(Duration::from_millis(5));
                arrived.map(|(waiting, _)| waiting.refused(false)).ok();
            }
            command.join().unwrap()
        });
        let error: Json = serde_json::from_str(&answer.unwrap().unwrap_err()).unwrap();
        let message = error["error"]["message"].as_str().unwrap();
        assert!(message.contains(says), "{message}");
    }

    for (id, says) in [("plan", Ok("forgotten")), ("plans", Err("there are: plan"))] {
        let stop = ["plugin", "dev", "--stop", id, "--as", "claude"];
        let answer = meanwhile(&terminal, &stop, || {
            let (waiting, access) = window.next();
            let about = waiting.about_folder(access, &window.plugins);
            assert!(matches!(about, Some(AboutFolder::Stop(it)) if it == id));
            if let Some(waiting) = waiting.stop(id, &choices) {
                waiting.stopped(Ok(()));
            }
        });
        match (answer.unwrap(), says) {
            (Ok(answer), Ok(says)) | (Err(answer), Err(says)) => {
                assert!(answer.contains(says), "{answer}");
            }
            (answer, _) => panic!("{answer:?}"),
        }
    }
}

/// With the window closed, or for who can only read.
#[test]
fn a_plugin_needs_the_window_and_the_permission_to_edit() {
    let terminal = Terminal::new();
    let folder = Folder::new();
    write(&folder, &plugin("plan", CODE));
    let at = folder.0.to_str().unwrap();
    let ask = |args: &[&str], agent| {
        let args = [&["plugin", "dev"], args, &["--as", agent]].concat();
        terminal
            .answer(&args, "", plugin("tally", CODE))
            .unwrap_err()
    };
    for args in [&[at][..], &["--stop", "plan"]] {
        assert_eq!(ask(args, "claude").code, ErrorCode::WindowClosed);
        let denied = ErrorCode::Core(nesso_core::ErrorCode::PermissionDenied);
        assert_eq!(ask(args, "reader").code, denied);
    }
    for args in [&[][..], &["--stop"], &["--watch", at], &[at, at]] {
        assert_eq!(ask(args, "claude").code, ErrorCode::InvalidParameter);
    }
    let mut window = Window::new(&terminal);
    for args in [&[at][..], &["--stop", "plan"]] {
        let args = [&["plugin", "dev"], args, &["--as", "reader"]].concat();
        let answer = meanwhile(&terminal, &args, || {
            let (waiting, access) = window.next();
            assert!(waiting.about_folder(access, &window.plugins).is_none());
            window.run(waiting, access).unwrap_err().refused(true);
        });
        assert!(answer.unwrap().unwrap_err().contains("only read"));
    }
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
    for line in [json!(["help"]), json!(["plugin", "spec"]), json!([])] {
        let mut stream = UnixStream::connect(path(&terminal.0.0)).unwrap();
        stream.write_all(format!("{line}\n").as_bytes()).unwrap();
        let mut answer = String::new();
        BufReader::new(&stream).read_line(&mut answer).unwrap();
        assert!(answer.ends_with('\n'), "{answer}");
        assert!(answer.contains("run nesso in a terminal"), "{answer}");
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
