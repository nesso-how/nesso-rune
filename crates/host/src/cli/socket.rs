//! How a command typed in a terminal reaches the open window: through a socket in the data folder.
//!
//! The terminal sends its arguments as a line of JSON, and the window answers `{ "ok": text }` or
//! `{ "error": text }`. Before a change it sends a space. So if the connection ends with nothing at
//! all, nothing was done, and the terminal can try again.

use super::{Asked, Request, failure, refuse};
use crate::{
    Error, ErrorCode, Plugins,
    agents::{Access, access, caller},
    storage::Storage,
};
use serde_json::{Value as Json, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::Duration,
};

/// What to print, as an answer or as an error.
pub type Answer = Result<String, String>;

/// What to answer, once this says that the changes are on disk.
type Reply = (Answer, Option<Receiver<Result<(), Error>>>);

fn path(folder: &Path) -> PathBuf {
    folder.join("nesso.sock")
}

/// The answer of the open window. None if there isn't one, or it closed before doing anything.
pub fn ask(folder: &Path, request: &Request) -> Result<Option<Answer>, Error> {
    let Ok(mut stream) = UnixStream::connect(path(folder)) else {
        return Ok(None);
    };
    let mut answer = Vec::new();
    // A window that closes can end this with an error too: what arrived says how far it was.
    stream
        .write_all(format!("{}\n", json!(request.args())).as_bytes())
        .and_then(|()| stream.read_to_end(&mut answer))
        .ok();
    if answer.is_empty() {
        return Ok(None);
    }
    let answer: Json = serde_json::from_slice(&answer).unwrap_or_default();
    let text = |name: &str| Some(answer.get(name)?.as_str()?.to_owned());
    match (text("ok"), text("error")) {
        (Some(text), _) => Ok(Some(Ok(text))),
        (_, Some(text)) => Ok(Some(Err(text))),
        _ => {
            let message = "Nesso closed before it could answer; check whether the change was made \
                           before trying again";
            Err(Error::new(ErrorCode::WindowClosed, message))
        }
    }
}

/// Takes what terminals ask, for the process that has the document open. `arrived` gets it from
/// other threads, with what its agent can do now.
pub fn listen(
    folder: &Path,
    arrived: impl Fn(Waiting, Option<Access>) + Clone + Send + 'static,
) -> io::Result<()> {
    let path = path(folder);
    // Left by a window that is gone: the document has one owner at a time.
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let folder = folder.to_owned();
    let accept = move || {
        for stream in listener.incoming() {
            let (folder, arrived) = (folder.clone(), arrived.clone());
            let serve = move |stream| serve(stream, &folder, arrived).ok();
            // Too many open files or threads: some may close.
            if stream
                .and_then(|stream| thread::Builder::new().spawn(move || serve(stream)))
                .is_err()
            {
                thread::sleep(Duration::from_millis(100));
            }
        }
    };
    thread::Builder::new().name("agents".into()).spawn(accept)?;
    Ok(())
}

fn serve(
    stream: UnixStream,
    folder: &Path,
    arrived: impl Fn(Waiting, Option<Access>),
) -> io::Result<()> {
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let (reply, replies) = channel();
    let read = || {
        let args = serde_json::from_str::<Json>(&line).ok();
        let args = args.as_ref().and_then(Json::as_array);
        let args = args.ok_or_else(|| {
            refuse("This nesso and the open one don't understand each other; reopen Nesso")
        })?;
        let args = args.iter().filter_map(Json::as_str).map(str::to_owned);
        let request = Request::read(args.collect(), io::empty())?;
        if let Asked::Help(_) | Asked::Plugin(_) = request.asked {
            return Err(refuse(
                "The open Nesso has no part in this; run nesso in a terminal",
            ));
        }
        let access = access(folder, &request.agent)?;
        Ok((request, access))
    };
    match read() {
        Ok((request, access)) => {
            let stream = stream.try_clone()?;
            let waiting = Waiting {
                request,
                stream,
                reply,
            };
            arrived(waiting, access);
        }
        Err(error) => drop(reply.send((Err(failure(&error)), None))),
    }
    // If it was dropped, closing without a word says that nothing was done.
    let Ok((mut answer, saved)) = replies.recv() else {
        return Ok(());
    };
    if let Some(Ok(Err(error))) = saved.map(|saved| saved.recv()) {
        let reason = error.reason.unwrap_or(error.message);
        let message = format!(
            "The change is made, but Nesso can't save it yet ({reason}); don't make it again, and \
             ask the person to look at Nesso"
        );
        answer = Err(failure(&Error::new(ErrorCode::Disk, message)));
    }
    let answer = match answer {
        Ok(text) => json!({ "ok": text }),
        Err(text) => json!({ "error": text }),
    };
    stream.set_nonblocking(false)?;
    (&stream).write_all(answer.to_string().as_bytes())
}

/// What a terminal asked, and is waiting for. Dropping it tells the terminal that nothing was done,
/// and it tries again by itself if its agent already has a permission.
#[derive(Debug)]
pub struct Waiting {
    request: Request,
    stream: UnixStream,
    reply: Sender<Reply>,
}

impl Waiting {
    pub fn agent(&self) -> &str {
        &self.request.agent
    }

    /// Does it, and answers once its changes are on disk. Says whether it changed the document, or
    /// gives itself back with no `access`: the person has to give one first.
    pub fn run(
        mut self,
        access: Option<Access>,
        plugins: &Plugins,
        storage: &mut Storage,
    ) -> Result<bool, Self> {
        if let Err(error) = self.request.check_agent(plugins) {
            self.fail(&error);
            return Ok(false);
        }
        let Some(access) = access else {
            return Err(self);
        };
        if access == Access::Edit && !self.start() {
            return Ok(false);
        }
        let before = storage.changes();
        let caller = caller(self.agent(), access);
        let answer = self.request.answer(&caller, plugins, storage);
        let changed = storage.changes() != before;
        let saved = changed.then(|| storage.saved());
        let answer = answer.map(|answer| answer.to_string());
        self.reply(answer.map_err(|error| failure(&error)), saved);
        Ok(changed)
    }

    /// The person hasn't answered yet.
    pub fn late(self) {
        let message = format!(
            "The person hasn't answered yet; ask them to answer in Nesso whether {} can use the \
             document, then try again",
            self.agent()
        );
        self.deny(message);
    }

    pub fn refused(self) {
        let message = format!(
            "The person decided that {} can't use the document; don't try again unless they tell \
             you to, after they reopen Nesso",
            self.agent()
        );
        self.deny(message);
    }

    fn deny(self, message: String) {
        self.fail(&Error::new(
            ErrorCode::Core(nesso_core::ErrorCode::PermissionDenied),
            message,
        ));
    }

    fn fail(self, error: &Error) {
        self.reply(Err(failure(error)), None);
    }

    fn reply(self, answer: Answer, saved: Option<Receiver<Result<(), Error>>>) {
        // Its thread waits for this as long as the process runs.
        self.reply.send((answer, saved)).ok();
    }

    /// Tells the terminal that a change may be made from now on. False if it isn't waiting any
    /// more: nobody would know of the change. It never blocks.
    fn start(&mut self) -> bool {
        // It sends nothing after the request, so there is something to read only at the end.
        let waits = |error: io::Error| error.kind() == io::ErrorKind::WouldBlock;
        self.stream.set_nonblocking(true).is_ok()
            && self.stream.read(&mut [0]).is_err_and(waits)
            && self.stream.write_all(b" ").is_ok()
    }
}

#[cfg(test)]
mod tests;
