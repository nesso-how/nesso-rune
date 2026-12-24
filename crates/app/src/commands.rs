//! The commands of plugins in the "…" menu of the project or of the graph, from what they ask to
//! the file they give.

use crate::{details, messages, remembered::write_whole, window::Nesso};
use nesso_core::FieldKind;
use nesso_host::{Command, file, read_file};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::checkbox::Checkbox;
use nesso_ui::components::context_menu::{MenuItem, context_menu, menu_button};
use nesso_ui::components::dialog::dialog;
use nesso_ui::components::link::link;
use nesso_ui::{Theme, t};
use rune::machine::Effects;
use rune::{El, FileDialogOptions, Tx, col};
use serde_json::{Map, Value as Json, json};
use std::{mem, path::PathBuf};

/// One command at a time, whose dialogs and files each have one answer, so a late one can't be
/// taken for another.
#[derive(Default)]
pub enum Phase {
    #[default]
    Idle,
    /// In our dialog.
    Asking(Request),
    /// In the system's dialog, like `Saving`.
    Choosing(Request),
    Reading(Request),
    /// The text of the file.
    Saving(String),
    Writing,
}

/// A command and what it is going to get.
#[derive(Clone)]
pub struct Request {
    pub command: Command,
    params: Map<String, Json>,
}

pub enum Event {
    Start(Request),
    /// The box of this parameter.
    Toggle(String),
    Confirm,
    Close,
    /// None if the person gave up.
    Chosen(Result<Option<PathBuf>, String>),
    Read(Result<String, String>),
    /// The command returned this file.
    Returned {
        name: String,
        contents: String,
    },
    /// The name of the file.
    Written(Result<String, String>),
}

pub enum Effect {
    /// Asks for a file with one of these extensions.
    Choose(Vec<String>),
    Read(PathBuf),
    Run(Request),
    /// Asks where to save the file with this name.
    Save(String),
    Write(PathBuf, String),
    Say(String),
    Refuse(String),
}

pub fn step(phase: &mut Phase, event: Event) -> Effects<Effect> {
    let (next, effect) = match (mem::take(phase), event) {
        (Phase::Idle, Event::Start(request)) if !request.command.dialogs.labels.is_empty() => {
            (Phase::Asking(request), None)
        }
        (Phase::Idle, Event::Start(request)) | (Phase::Asking(request), Event::Confirm) => {
            match &request.command.dialogs.opens {
                Some((_, extensions)) => {
                    let extensions = extensions.iter().map(|it| it.to_string()).collect();
                    (Phase::Choosing(request), Some(Effect::Choose(extensions)))
                }
                None => (Phase::Idle, Some(Effect::Run(request))),
            }
        }
        (Phase::Asking(mut request), Event::Toggle(name)) => {
            let is_on = request.params.get(&name) == Some(&true.into());
            request.params.insert(name, (!is_on).into());
            (Phase::Asking(request), None)
        }
        (Phase::Asking(_), Event::Close)
        | (Phase::Choosing(_) | Phase::Saving(_), Event::Chosen(Ok(None))) => (Phase::Idle, None),
        (Phase::Choosing(request), Event::Chosen(Ok(Some(path)))) => {
            (Phase::Reading(request), Some(Effect::Read(path)))
        }
        (Phase::Reading(mut request), Event::Read(Ok(text))) => {
            if let Some((name, _)) = &request.command.dialogs.opens {
                request.params.insert(name.to_string(), text.into());
            }
            (Phase::Idle, Some(Effect::Run(request)))
        }
        (Phase::Idle, Event::Returned { name, contents }) => {
            (Phase::Saving(contents), Some(Effect::Save(name)))
        }
        (Phase::Saving(contents), Event::Chosen(Ok(Some(path)))) => {
            (Phase::Writing, Some(Effect::Write(path, contents)))
        }
        (Phase::Writing, Event::Written(Ok(name))) => {
            let said = t!("notice.saved", name = name);
            (Phase::Idle, Some(Effect::Say(said)))
        }
        (Phase::Choosing(_) | Phase::Saving(_), Event::Chosen(Err(reason))) => {
            let why = t!("error.no-file-chooser", reason = reason);
            (Phase::Idle, Some(Effect::Refuse(why)))
        }
        (Phase::Reading(_), Event::Read(Err(reason))) => {
            let why = t!("error.file-not-read", reason = reason);
            (Phase::Idle, Some(Effect::Refuse(why)))
        }
        (Phase::Writing, Event::Written(Err(reason))) => {
            let why = t!("error.file-not-written", reason = reason);
            (Phase::Idle, Some(Effect::Refuse(why)))
        }
        (phase, _) => (phase, None),
    };
    *phase = next;
    effect.map_or_else(Effects::none, Effects::one)
}

pub fn handle(nesso: &mut Nesso, event: Event, tx: &mut Tx) {
    for effect in step(&mut nesso.command, event) {
        match effect {
            Effect::Choose(extensions) => {
                let extensions: Vec<_> = extensions.iter().map(String::as_str).collect();
                let kind = extensions.join(", ").to_uppercase();
                tx.open_file(FileDialogOptions::new().filter(kind, &extensions), chosen);
            }
            Effect::Save(name) => {
                let options = FileDialogOptions {
                    file_name: Some(name),
                    ..FileDialogOptions::new()
                };
                tx.save_file(options, chosen);
            }
            Effect::Read(path) => {
                let read = move || {
                    let text = read_file(&path);
                    Event::Read(text.map_err(|error| error.reason.unwrap_or(error.message)))
                };
                nesso.work("read file", read, handle);
            }
            Effect::Write(path, contents) => {
                let write = move || {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let written = write_whole(&path, &contents).map(|()| name.into_owned());
                    Event::Written(written.map_err(|error| error.to_string()))
                };
                nesso.work("write file", write, handle);
            }
            Effect::Run(request) => run(nesso, request, tx),
            Effect::Say(said) => messages::say(nesso, said, false, tx),
            Effect::Refuse(why) => nesso.refused = Some(why),
        }
    }
}

fn chosen(nesso: &mut Nesso, file: rune::FileDialogResult, tx: &mut Tx) {
    let file = file.map_err(|error| error.to_string());
    handle(nesso, Event::Chosen(file), tx);
}

/// If it is refused, the window says why, as for any other change.
fn run(nesso: &mut Nesso, Request { command, params }: Request, tx: &mut Tx) {
    let Some(answer) = nesso.run(&command.id, params.into()) else {
        return;
    };
    if let Some((name, contents)) = file(&answer).filter(|_| command.dialogs.saves) {
        let (name, contents) = (name.to_owned(), contents.to_owned());
        return handle(nesso, Event::Returned { name, contents }, tx);
    }
    let last = nesso.document().and_then(|document| document.next_undo());
    let can_undo = last.is_some_and(|step| *step.command == *command.id);
    messages::say(nesso, t!("notice.done", what = command.label), can_undo, tx);
}

/// Those that need nothing else than what the window can give them: the open project, a file, and
/// the answers to their questions.
pub fn requests(nesso: &Nesso) -> impl Iterator<Item = Request> {
    let project = &nesso.explorer.open;
    nesso.plugins.own_commands().filter_map(move |command| {
        let mut params = Map::new();
        for (name, field) in &command.params {
            let dialogs = &command.dialogs;
            let is_project = matches!(&field.kind, FieldKind::Ref(to) if **to == *"project");
            if let Some(project) = project.as_ref().filter(|_| is_project) {
                params.insert(name.to_string(), json!(project));
            } else if dialogs.labels.contains_key(name) {
                params.insert(name.to_string(), false.into());
            } else if field.required && !matches!(&dialogs.opens, Some((it, _)) if it == name) {
                return None;
            }
        }
        let command = command.clone();
        Some(Request { command, params })
    })
}

/// The button of the menu, and the menu when it is open. Nothing without commands.
pub fn menu(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) -> Option<El> {
    let mut requests = requests(nesso).peekable();
    requests.peek()?;
    let menu = context_menu("commands", nesso.details.menu, details::MENU);
    let menu = requests.fold(menu, |menu, request| {
        menu.item(MenuItem::new(&request.command.label).on_select_tx(start(request)))
    });
    menu.on_close(|nesso: &mut Nesso| nesso.details.menu = None)
        .build_overlay(theme, overlays);
    let button = menu_button(theme, |nesso: &mut Nesso, at| nesso.details.menu = Some(at));
    Some(button.key(details::MENU))
}

fn start(request: Request) -> impl Fn(&mut Nesso, &mut Tx) {
    move |nesso, tx| {
        nesso.details.menu = None;
        handle(nesso, Event::Start(request.clone()), tx);
    }
}

/// Those that take a file, for a document with nothing in it yet.
pub fn links(nesso: &Nesso, theme: &'static Theme) -> impl Iterator<Item = El> {
    let requests = requests(nesso).filter(|it| it.command.dialogs.opens.is_some());
    requests.map(|request| {
        let link = link(theme, &request.command.label);
        link.on_press(start(request)).build(theme)
    })
}

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let Phase::Asking(Request { command, params }) = &nesso.command else {
        return;
    };
    let boxes = command.dialogs.labels.iter().map(|(name, label)| {
        let is_on = params.get(&**name) == Some(&true.into());
        let name = name.to_string();
        let toggle =
            move |nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Toggle(name.clone()), tx);
        let checkbox = Checkbox::new(is_on).label(label).wrap();
        checkbox.on_toggle_tx(toggle).build(theme)
    });
    let close = |nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Close, tx);
    let buttons = [
        Button::new(t!("cancel"))
            .variant(ButtonVariant::Outline)
            .on_press(close),
        Button::new(t!("continue"))
            .variant(ButtonVariant::Submit)
            .on_press(|nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Confirm, tx)),
    ];
    let buttons = buttons.map(|button| button.build(theme));
    let body = col().w_full().gap(10.0).children(boxes);
    dialog("command", &command.label, body, buttons)
        .open(true)
        .focus_return(details::MENU)
        .on_close_tx(close)
        .build(theme, overlays);
}
