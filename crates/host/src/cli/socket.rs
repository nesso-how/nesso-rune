//! How a command typed in a terminal reaches the open window: through a socket in the data folder.
//!
//! The terminal sends its arguments as a line of JSON, and the window answers `{ "ok": text }` or
//! `{ "error": text }`. Before a change it sends a space. So if the connection ends with nothing at
//! all, nothing was done, and the terminal can try again.

use super::{Asked, Candidate, Request, denied, failure, refuse};
use crate::{
    Choices, Error, ErrorCode, Plugins, Sources,
    agents::{Access, access, agents, caller, read_only},
    display_path,
    plugins::is_off,
    storage::Storage,
};
use nesso_core::Document;
use serde_json::{Value as Json, json};
#[cfg(unix)]
use std::os::unix::{
    fs::PermissionsExt,
    net::{UnixListener, UnixStream},
};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::Shutdown,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
    time::Duration,
};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

mod study;

macro_rules! studying {
    ($folder:expr, $($arg:tt)*) => { study::mark($folder, format_args!($($arg)*)) };
}

/// What to print, as an answer or as an error.
pub type Answer = Result<String, String>;

/// What to answer, once this says that the changes are on disk.
type Reply = (Answer, Option<Receiver<Result<(), Error>>>);

fn path(folder: &Path) -> PathBuf {
    folder.join("nesso.sock")
}

/// The answer of the open window. None if there isn't one, or it closed before doing anything.
pub fn ask(folder: &Path, request: &Request) -> Result<Option<Answer>, Error> {
    studying!(folder, "terminal: connect");
    let Ok(mut stream) = UnixStream::connect(path(folder)) else {
        studying!(folder, "terminal: connect failed; trying local command");
        return Ok(None);
    };
    let mut answer = Vec::new();
    // A window that closes can end this with an error too: what arrived says how far it was.
    studying!(folder, "terminal: send request");
    let result = stream
        .write_all(format!("{}\n", json!(request.args())).as_bytes())
        .and_then(|()| {
            studying!(folder, "terminal: recv through EOF");
            study::Reading::new(&mut stream, folder)?.read_to_end(&mut answer)
        });
    studying!(
        folder,
        "terminal: request/reply I/O returned {result:?}, {} bytes",
        answer.len()
    );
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
/// other threads, with what its agent can do now. No plugin in a folder can have the id of one of
/// `bundled`, themes included.
pub fn listen(
    folder: &Path,
    bundled: fn() -> Vec<Sources>,
    arrived: impl Fn(Waiting, Option<Access>) + Clone + Send + 'static,
) -> io::Result<()> {
    let path = path(folder);
    // Left by a window that is gone: the document has one owner at a time.
    match fs::remove_file(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(&path)?;
    studying!(folder, "listener: bound");
    #[cfg(unix)]
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let folder = folder.to_owned();
    let accept = move || {
        for stream in listener.incoming() {
            studying!(
                &folder,
                "listener: accept returned err={:?}",
                stream.as_ref().err()
            );
            let (folder, arrived) = (folder.clone(), arrived.clone());
            let serve = move |stream| serve(stream, &folder, bundled, arrived).ok();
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
    bundled: fn() -> Vec<Sources>,
    arrived: impl Fn(Waiting, Option<Access>),
) -> io::Result<()> {
    let stream = Arc::new(stream);
    let mut line = String::new();
    studying!(folder, "worker: read request line");
    BufReader::new(stream.as_ref()).read_line(&mut line)?;
    studying!(folder, "worker: decode request and look up access");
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
        // Here, and not on the thread of the window.
        let candidate = match &request.asked {
            Asked::Load(path) => Some(Candidate::read(path.as_ref(), bundled())?),
            _ => None,
        };
        // Its agent couldn't use Nesso any more.
        if let Some(Candidate { id, .. }) = &candidate
            && (*id == request.agent || agents(folder)?.contains_key(id))
        {
            return Err(refuse(&format!(
                "{id} is the name of an agent; change nesso.id in package.json"
            )));
        }
        Ok((request, access, candidate))
    };
    match read() {
        Ok((request, access, candidate)) => {
            studying!(folder, "worker: prepare socket for window");
            let waiting = Waiting {
                request,
                candidate: candidate.map(Box::new),
                stream: Arc::clone(&stream),
                reply,
                study_folder: folder.to_owned(),
            };
            studying!(folder, "worker: hand request to window");
            arrived(waiting, access);
        }
        Err(error) => drop(reply.send((Err(failure(&error)), None))),
    }
    // If it was dropped, closing without a word says that nothing was done.
    studying!(folder, "worker: await reply from window");
    let Ok((mut answer, saved)) = replies.recv() else {
        studying!(folder, "worker: window dropped request, closing");
        return Ok(());
    };
    studying!(
        folder,
        "worker: got reply, waiting for disk={}",
        saved.is_some()
    );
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
    studying!(folder, "worker: set blocking mode");
    let blocking = stream.set_nonblocking(false);
    studying!(folder, "worker: set blocking returned {blocking:?}");
    blocking?;
    let answer = answer.to_string();
    studying!(folder, "worker: send {} reply bytes", answer.len());
    let wrote = stream.as_ref().write_all(answer.as_bytes());
    studying!(folder, "worker: send reply returned {wrote:?}");
    wrote?;
    // The terminal reads through EOF. End the reply even if the window still holds the stream.
    if std::env::var_os("NESSO_SOCKET_STUDY_SKIP_SHUTDOWN").is_some() {
        studying!(folder, "worker: closing without shutdown");
        return Ok(());
    }
    studying!(folder, "worker: shutdown write side");
    let shut = stream.shutdown(Shutdown::Write);
    studying!(folder, "worker: shutdown returned {shut:?}, closing");
    shut
}

/// What a command about a plugin in a folder is for.
#[cfg_attr(windows, allow(clippy::large_enum_variant))]
pub enum AboutFolder {
    Load(Candidate),
    /// The id of the one to forget.
    Stop(String),
}

/// What the window shows: the id of the open project, if there is one, and those selected.
pub struct Screen<'a> {
    pub project: Option<&'a str>,
    pub selected: &'a [String],
}

impl Screen<'_> {
    fn json(&self, document: &Document) -> Json {
        let project = self.project.and_then(|id| document.get(id));
        let project = project.map(|it| json!({ "id": *it.id, "name": it.text("name") }));
        let selected = self.selected.iter().filter_map(|id| document.get(id));
        let selected = selected.map(|it| {
            let (id, kind) = (&*it.id, &*it.type_name);
            match it.text("name") {
                Some(name) => json!({ "id": id, "type": kind, "name": name }),
                None => json!({ "id": id, "type": kind }),
            }
        });
        json!({ "project": project, "selected": selected.collect::<Json>() })
    }
}

/// What a terminal asked, and is waiting for. Dropping it tells the terminal that nothing was done,
/// and it tries again by itself if its agent already has a permission.
#[derive(Debug)]
pub struct Waiting {
    request: Request,
    /// The plugin to load, read once.
    candidate: Option<Box<Candidate>>,
    stream: Arc<UnixStream>,
    reply: Sender<Reply>,
    study_folder: PathBuf,
}

impl Waiting {
    pub fn agent(&self) -> &str {
        &self.request.agent
    }

    /// What it asks about a plugin in a folder, if its agent can do that. The window does it instead
    /// of [`run`](Self::run).
    pub fn about_folder(&self, access: Option<Access>, plugins: &Plugins) -> Option<AboutFolder> {
        if access != Some(Access::Edit) || self.request.check_agent(plugins).is_err() {
            return None;
        }
        match &self.request.asked {
            Asked::Load(_) => self.candidate.as_deref().cloned().map(AboutFolder::Load),
            Asked::Stop(id) => Some(AboutFolder::Stop(id.clone())),
            _ => None,
        }
    }

    /// Loads this plugin, the one it asks for, and answers. Gives itself back if the person has to
    /// agree first, to its folder or to what it can do. Says whether these files are now those of the
    /// plugin, even if they can't be enabled: not if a version from before is still running.
    pub fn load(
        mut self,
        plugin: &Candidate,
        choices: &Choices,
        plugins: &mut Plugins,
        storage: &mut Storage,
    ) -> Result<bool, Self> {
        let Candidate {
            id, wants, files, ..
        } = plugin;
        let agreed = choices.folders.get(id);
        if agreed.is_some() && choices.off.contains(id) {
            self.fail(is_off(id));
            return Ok(false);
        }
        let Some(agreed) = agreed.filter(|agreed| wants.is_within(agreed)) else {
            return Err(self);
        };
        if !self.start() {
            return Ok(false);
        }
        let result = plugins.load(id, agreed, Ok(files.clone()), storage);
        let is_kept = result.is_ok() || plugins.refusal(id).is_some();
        let answer = result.map(|()| {
            format!(
                "The open Nesso now has {id} as it is in {}. After a change, run this again",
                display_path(&agreed.folder)
            )
        });
        self.reply(answer, None);
        Ok(is_kept)
    }

    /// Gives itself back if there is a plugin in a folder with this id to forget, or else says so.
    pub fn stop(mut self, id: &str, choices: &Choices) -> Option<Self> {
        if choices.folders.contains_key(id) {
            return self.start().then_some(self);
        }
        let known: Vec<_> = choices.folders.keys().map(String::as_str).collect();
        let known = if known.is_empty() {
            "there are none".into()
        } else {
            format!("those there are: {}", known.join(", "))
        };
        self.fail(refuse(&format!(
            "No plugin in a folder has the id {id:?}; {known}"
        )));
        None
    }

    /// The person's settings don't have the plugin any more, or this went wrong.
    pub fn stopped(self, result: Result<(), Error>) {
        let answer = result.map(|()| {
            "Nesso has forgotten the plugin. Its records stay in the document".to_owned()
        });
        self.reply(answer, None);
    }

    /// Does it, and answers once its changes are on disk. Says whether it changed the document, or
    /// gives itself back if `access` isn't enough: the person has to give more first.
    pub fn run(
        mut self,
        access: Option<Access>,
        screen: &Screen,
        plugins: &Plugins,
        storage: &mut Storage,
    ) -> Result<bool, Self> {
        if let Err(error) = self.request.check_agent(plugins) {
            self.fail(error);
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
        let answer = match self.request.asked {
            Asked::Window => Ok(screen.json(storage.document())),
            _ => self.request.run(&caller, plugins, storage),
        };
        if access == Access::Read && answer.as_ref().is_err_and(denied) {
            return Err(self);
        }
        let changed = storage.changes() != before;
        let saved = changed.then(|| storage.saved());
        let answer = answer.map(|answer| answer.to_string());
        self.reply(answer, saved);
        Ok(changed)
    }

    /// The person hasn't answered yet, about an agent that can already read or not.
    pub fn late(self, reads: bool) {
        let what = if reads { "edit" } else { "use" };
        let message = format!(
            "The person hasn't answered yet; ask them to answer in Nesso whether {} can {what} the \
             document, then try again",
            self.agent()
        );
        self.deny(message);
    }

    /// The person said no, about an agent that can already read or not.
    pub fn refused(self, reads: bool) {
        let (what, how) = if reads {
            ("can only read", "let it edit")
        } else {
            ("can't use the document", "allow it")
        };
        let message = format!(
            "The person decided that {} {what}, so nothing has changed; don't try again unless \
             they tell you to, after they {how} on the Agents page of Nesso",
            self.agent()
        );
        self.deny(message);
    }

    /// The person has just chosen that its agent only reads, and it wants to change something.
    pub fn read_only(self) {
        let message = read_only(self.agent()).message;
        self.deny(message);
    }

    /// What the person chose isn't on disk, and the window says why.
    pub fn unsaved(self) {
        let message = "Nesso couldn't save what the person chose, so nothing has changed; ask them \
                       to look at Nesso, which says why, then try again";
        self.deny(message.into());
    }

    /// [`late`](Self::late) and [`refused`](Self::refused) for the question about the plugin that it
    /// asks to load.
    pub fn not_agreed(self, refused: bool) {
        let message = if refused {
            "The person decided not to load this plugin; don't try again unless they tell you to, \
             after they reopen Nesso"
        } else {
            "The person hasn't answered yet; ask them to answer in Nesso whether to load this \
             plugin, then try again"
        };
        self.deny(message.into());
    }

    fn deny(self, message: String) {
        self.fail(Error::new(
            ErrorCode::Core(nesso_core::ErrorCode::PermissionDenied),
            message,
        ));
    }

    fn fail(self, error: Error) {
        self.reply(Err(error), None);
    }

    fn reply(self, answer: Result<String, Error>, saved: Option<Receiver<Result<(), Error>>>) {
        let answer = answer.map_err(|error| failure(&error));
        // Its thread waits for this as long as the process runs.
        studying!(&self.study_folder, "window: hand reply to worker");
        let sent = self.reply.send((answer, saved));
        studying!(
            &self.study_folder,
            "window: reply queued for worker={}",
            sent.is_ok()
        );
    }

    /// Tells the terminal that a change may be made from now on. False if it isn't waiting any
    /// more: nobody would know of the change. It never blocks.
    fn start(&mut self) -> bool {
        // It sends nothing after the request, so there is something to read only at the end.
        let mut stream = self.stream.as_ref();
        studying!(&self.study_folder, "window: set nonblocking mode");
        let nonblocking = stream.set_nonblocking(true);
        studying!(
            &self.study_folder,
            "window: set nonblocking returned {nonblocking:?}"
        );
        if nonblocking.is_err() {
            return false;
        }
        studying!(
            &self.study_folder,
            "window: recv to check terminal is still there"
        );
        let receive = stream.read(&mut [0]);
        studying!(
            &self.study_folder,
            "window: check recv returned {receive:?}"
        );
        if !receive.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock) {
            return false;
        }
        studying!(&self.study_folder, "window: send change marker");
        let marker = stream.write_all(b" ");
        studying!(
            &self.study_folder,
            "window: send marker returned {marker:?}"
        );
        marker.is_ok()
    }
}

#[cfg(test)]
mod tests;
