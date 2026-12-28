//! Temporary diagnostics for the native socket study. Successful tests do no diagnostic I/O.

use super::UnixStream;
use std::{
    fmt,
    io::{self, Read},
    path::Path,
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

struct Trace {
    start: Instant,
    events: Mutex<Vec<String>>,
}

static TRACE: OnceLock<Option<Trace>> = OnceLock::new();

pub(super) fn mark(folder: &Path, event: fmt::Arguments<'_>) {
    let trace = TRACE.get_or_init(|| {
        std::env::var_os("NESSO_SOCKET_STUDY")?;
        thread::spawn(dump);
        Some(Trace {
            start: Instant::now(),
            events: Mutex::new(Vec::new()),
        })
    });
    if let Some(trace) = trace {
        let time = trace.start.elapsed().as_millis();
        let folder = folder.file_name().unwrap_or(folder.as_os_str());
        let thread = thread::current().id();
        trace
            .events
            .lock()
            .unwrap()
            .push(format!("{time:>6}ms {folder:?} {thread:?} {event}"));
    }
}

fn dump() {
    let mut previous = 0;
    loop {
        thread::sleep(Duration::from_secs(8));
        let Some(Some(trace)) = TRACE.get() else {
            continue;
        };
        let events = trace.events.lock().unwrap();
        if events.len() == previous {
            continue;
        }
        let snapshot = events[previous..].join("\n");
        previous = events.len();
        drop(events);
        eprintln!("--- Socket study: thread stages ---\n{snapshot}");
    }
}

pub(super) struct Reading<'a> {
    stream: &'a mut UnixStream,
    folder: &'a Path,
    nonblocking: bool,
}

impl<'a> Reading<'a> {
    pub(super) fn new(stream: &'a mut UnixStream, folder: &'a Path) -> io::Result<Self> {
        let nonblocking = std::env::var_os("NESSO_SOCKET_STUDY_NONBLOCKING").is_some();
        if nonblocking {
            stream.set_nonblocking(true)?;
        }
        Ok(Self {
            stream,
            folder,
            nonblocking,
        })
    }
}

impl Read for Reading<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let result = self.stream.read(buf);
            if self.nonblocking
                && result
                    .as_ref()
                    .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
            {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            mark(
                self.folder,
                format_args!("terminal: recv returned {result:?}"),
            );
            return result;
        }
    }
}
