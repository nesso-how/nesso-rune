//! Temporary native probes for interrupted replies and for a mixed update.

use super::*;

#[test]
#[ignore = "the socket study runs this as the window process"]
fn waits_to_exit() {
    let path = std::env::var_os("NESSO_STUDY_SOCKET").unwrap();
    let listener = UnixListener::bind(path).unwrap();
    println!("\nsocket is listening");
    let (mut stream, _) = listener.accept().unwrap();
    let mut request = String::new();
    BufReader::new(&stream).read_line(&mut request).unwrap();
    assert!(request.ends_with('\n'));
    if std::env::var_os("NESSO_STUDY_STARTED").is_some() {
        stream.write_all(b" ").unwrap();
    }
    println!("request received");
    io::stdin().read_line(&mut String::new()).unwrap();
}

#[test]
fn an_interrupted_reply_leaves_no_doubt_until_a_change_starts() {
    let request = Request::read(
        [CREATE, &["claude"]]
            .concat()
            .into_iter()
            .map(str::to_owned)
            .collect(),
        io::empty(),
    )
    .unwrap();
    for (kill, started) in [(false, true), (true, false), (true, true)] {
        let folder = Folder::new();
        let socket = path(&folder.0);
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--ignored",
                "--exact",
                "--nocapture",
                "cli::socket::tests::study_cases::waits_to_exit",
            ])
            .env("NESSO_STUDY_SOCKET", socket)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if started {
            command.env("NESSO_STUDY_STARTED", "1");
        }
        let mut child = command.spawn().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(output.any(|line| line.unwrap() == "socket is listening"));
        thread::scope(|scope| {
            let reply = scope.spawn(|| ask(&folder.0, &request));
            assert!(output.any(|line| line.unwrap() == "request received"));
            // Let the reader block before ending the peer.
            thread::sleep(Duration::from_millis(100));
            if kill {
                child.kill().unwrap();
            } else {
                drop(child.stdin.take());
            }
            assert_ne!(child.wait().unwrap().success(), kill);
            eprintln!("window process reaped: killed={kill}, sent marker={started}");
            let reply = reply.join().unwrap();
            if started {
                assert_eq!(reply.unwrap_err().code, ErrorCode::WindowClosed);
            } else {
                assert_eq!(reply, Ok(None));
            }
            eprintln!("terminal returned: killed={kill}, sent marker={started}");
        });
    }
}

#[cfg(unix)]
#[test]
#[ignore = "the mixed-update study runs this with two versions of the host"]
fn mixed_version_peer() {
    let folder = std::env::var_os("NESSO_STUDY_FOLDER").unwrap();
    let terminal = std::mem::ManuallyDrop::new(Terminal(Folder(folder.into())));
    if std::env::var_os("NESSO_STUDY_WINDOW").is_none() {
        assert_eq!(
            terminal.answer(&["window", "--as", "claude"], "", plugin("tally", CODE)),
            Ok(Ok(r#"{"project":null,"selected":[]}"#.into()))
        );
        return;
    }

    let mut window = Window::new(&terminal);
    println!("\nsocket is listening");
    let (waiting, access) = window.next();
    assert!(!window.run(waiting, access).unwrap());
    // Let this version's socket worker finish before the process exits.
    io::stdin().read_line(&mut String::new()).unwrap();
}

#[cfg(unix)]
#[test]
#[ignore = "run after building the socket from before the update"]
fn an_updated_terminal_or_window_can_talk_to_a_peer_from_before() {
    let updated = std::env::current_exe().unwrap();
    let old = PathBuf::from(std::env::var_os("NESSO_STUDY_LEGACY_EXE").unwrap());
    for (window, client) in [(&old, &updated), (&updated, &old)] {
        let terminal = Terminal::new();
        let peer = |exe: &Path| {
            let mut command = Command::new(exe);
            command
                .args([
                    "--ignored",
                    "--exact",
                    "--nocapture",
                    "cli::socket::tests::study_cases::mixed_version_peer",
                ])
                .env("NESSO_STUDY_FOLDER", &terminal.0.0);
            command
        };
        let mut window = peer(window)
            .env("NESSO_STUDY_WINDOW", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(window.stdout.take().unwrap()).lines();
        let ready = output.any(|line| line.unwrap() == "socket is listening");
        let status = peer(client).env_remove("NESSO_STUDY_WINDOW").status();
        drop(window.stdin.take());
        assert!(window.wait().unwrap().success());
        assert!(ready && status.unwrap().success());
        eprintln!("Mixed update passed with terminal {}", client.display());
    }
}
