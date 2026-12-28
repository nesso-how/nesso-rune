//! Temporary diagnostics for the native socket study. Successful tests do no diagnostic I/O.

use std::{
    fmt,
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
