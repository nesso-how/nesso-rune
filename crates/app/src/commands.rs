//! The commands of plugins in the "…" menu of the header, from what they ask to the file they give.

use crate::{
    center, explorer,
    messages::{self, Done},
    remembered::write_whole,
    window::Nesso,
};
use nesso_core::FieldKind;
use nesso_host::{Command, Returns, file, file_name, read_file};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::checkbox::Checkbox;
use nesso_ui::components::context_menu::{MenuItem, context_menu, menu_button};
use nesso_ui::components::dialog::dialog;
use nesso_ui::components::scene::Picture;
use nesso_ui::{Theme, t};
use rune::machine::{Attempt, Effects, Seq};
use rune::{El, FileDialogOptions, PointerPress, Tx, col};
use serde_json::{Map, Value as Json, json};
use std::{mem, path::PathBuf};

/// The button of the menu.
const MENU: &str = "commands-more";

#[derive(Default)]
pub struct Commands {
    /// Where the menu is open.
    pub menu: Option<PointerPress>,
    pub phase: Phase,
    attempts: Seq,
}

impl Commands {
    pub fn reset(&mut self) {
        self.attempts.next();
        *self = Self {
            attempts: self.attempts,
            ..Self::default()
        };
    }
}

/// One command at a time. The phase identifies its expected answer; a reset invalidates old callbacks.
#[derive(Default)]
pub enum Phase {
    #[default]
    Idle,
    /// In our dialog.
    Asking(Request),
    /// In the system's dialog, like `Saving`.
    Choosing(Request),
    Reading(Request),
    Saving(Contents),
    Writing,
}

/// A command and what it is going to get.
#[derive(Clone)]
pub struct Request {
    pub command: Command,
    params: Map<String, Json>,
    /// The one on screen, for a picture.
    theme: &'static Theme,
}

/// Of the file to save.
pub enum Contents {
    Text(String),
    /// Drawn only when it is written, off the UI thread.
    Picture(Picture),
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
    /// The command returned this file, with this name.
    Returned(String, Contents),
    /// The file, and whether it is a picture.
    Written(Result<(PathBuf, bool), String>),
}

pub enum Effect {
    /// Asks for a file with one of these extensions.
    Choose(Vec<String>),
    Read(PathBuf),
    Run(Request),
    /// Asks where to save the file with this name.
    Save(String),
    Write(PathBuf, Contents),
    /// Says that this file is there, and offers to open a picture.
    Saved(PathBuf, bool),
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
        (Phase::Idle, Event::Returned(name, contents)) => {
            (Phase::Saving(contents), Some(Effect::Save(name)))
        }
        (Phase::Saving(contents), Event::Chosen(Ok(Some(path)))) => {
            (Phase::Writing, Some(Effect::Write(path, contents)))
        }
        (Phase::Writing, Event::Written(Ok((path, is_picture)))) => {
            (Phase::Idle, Some(Effect::Saved(path, is_picture)))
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
    let attempt = nesso.commands.attempts.current();
    for effect in step(&mut nesso.commands.phase, event) {
        match effect {
            Effect::Choose(extensions) => {
                let extensions: Vec<_> = extensions.iter().map(String::as_str).collect();
                let kind = extensions.join(", ").to_uppercase();
                tx.open_file(
                    FileDialogOptions::new().filter(kind, &extensions),
                    chosen(attempt),
                );
            }
            Effect::Save(name) => {
                let options = FileDialogOptions {
                    file_name: Some(name),
                    ..FileDialogOptions::new()
                };
                tx.save_file(options, chosen(attempt));
            }
            Effect::Read(path) => {
                let read = move || {
                    let text =
                        read_file(&path).map_err(|error| error.reason.unwrap_or(error.message));
                    (attempt, Event::Read(text))
                };
                nesso.work("read file", read, answered);
            }
            Effect::Write(path, contents) => {
                let write = move || {
                    let is_picture = matches!(contents, Contents::Picture(_));
                    let contents = match contents {
                        Contents::Text(text) => Ok(text.into_bytes()),
                        Contents::Picture(picture) => picture.to_png(),
                    };
                    let write =
                        |contents| write_whole(&path, contents).map_err(|error| error.to_string());
                    let result = contents.and_then(write).map(|()| (path, is_picture));
                    (attempt, Event::Written(result))
                };
                nesso.work("write file", write, answered);
            }
            Effect::Run(request) => run(nesso, request, tx),
            Effect::Saved(path, is_picture) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let mut done = Done::held(t!("notice.saved", name = name), false);
                done.opens = is_picture.then_some(path);
                messages::show(nesso, done, tx);
            }
            Effect::Refuse(why) => nesso.refused = Some(why),
        }
    }
}

fn chosen(attempt: Attempt) -> impl Fn(&mut Nesso, rune::FileDialogResult, &mut Tx) {
    move |nesso, file, tx| {
        let file = file.map_err(|error| error.to_string());
        answered(nesso, (attempt, Event::Chosen(file)), tx);
    }
}

fn answered(nesso: &mut Nesso, (attempt, event): (Attempt, Event), tx: &mut Tx) {
    if nesso.commands.attempts.current() == attempt {
        handle(nesso, event, tx);
    }
}

/// If it is refused, the window says why, as for any other change.
fn run(nesso: &mut Nesso, request: Request, tx: &mut Tx) {
    let Request {
        command,
        params,
        theme,
    } = request;
    // Turned off while its file was chosen or read.
    let is_there = nesso.plugins.own_commands().any(|it| it.id == command.id);
    if !is_there {
        return;
    }
    // First, because the command can change what is on screen, or be refused with it.
    let picture = match command.dialogs.returns {
        Some(Returns::Picture) => match center::picture(nesso, theme) {
            Ok(picture) => Some(picture),
            Err(why) => {
                nesso.refused = Some(why);
                return;
            }
        },
        _ => None,
    };
    let plugins = nesso.plugins.clone();
    let mut can_undo = false;
    let answer = nesso.change(|storage, person| {
        let before = storage.changes();
        let answer = plugins.run(&command.id, params.into(), person, storage);
        can_undo = storage.changes() != before;
        answer
    });
    let Some(answer) = answer else { return };
    let returned = match (command.dialogs.returns, picture) {
        (Some(Returns::File), _) => {
            file(&answer).map(|(name, text)| (name.to_owned(), Contents::Text(text.into())))
        }
        (_, Some((label, picture))) => file_name(&answer)
            .map(|name| (format!("{name} - {label}.png"), Contents::Picture(picture))),
        _ => None,
    };
    if let Some((name, contents)) = returned {
        return handle(nesso, Event::Returned(for_a_file(&name), contents), tx);
    }
    let said = answer["message"].as_str().map(str::trim);
    let said = match said.filter(|said| !said.is_empty()) {
        Some(said) => said.to_owned(),
        None => t!("notice.done", what = command.label),
    };
    messages::say(nesso, said, can_undo, tx);
}

/// Without what the name of a file can't have on some system.
pub fn for_a_file(name: &str) -> String {
    let is_out = |c: char| c.is_control() || c.is_whitespace() || r#"\/:*?"<>|"#.contains(c);
    let clean = |name: &str| {
        let parts = name.split(is_out).filter(|part| !part.is_empty());
        parts.collect::<Vec<_>>().join(" ")
    };
    // Apart, so that no space is left before the extension.
    match name
        .rsplit_once('.')
        .map(|(name, end)| (clean(name), clean(end)))
    {
        // With no name the file would be hidden.
        Some((name, extension)) if name.is_empty() => format!("Nesso.{extension}"),
        Some((name, extension)) => format!("{name}.{extension}"),
        None => clean(name),
    }
}

/// Those that need nothing else than what the window can give them: the open project, a file, and
/// the answers to their questions.
pub fn requests(nesso: &Nesso, theme: &'static Theme) -> impl Iterator<Item = Request> {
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
        Some(Request {
            command,
            params,
            theme,
        })
    })
}

/// The button of the menu, about the open project or the graph, and the menu when it is open.
/// Nothing without commands.
pub fn menu(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) -> Option<El> {
    let mut requests = requests(nesso, theme).peekable();
    requests.peek()?;
    let menu = context_menu("commands", nesso.commands.menu, MENU);
    let menu = requests.fold(menu, |menu, request| {
        menu.item(MenuItem::new(&request.command.label).on_select_tx(start(request)))
    });
    menu.on_close(|nesso: &mut Nesso| nesso.commands.menu = None)
        .build_overlay(theme, overlays);
    let label = t!("actions-for", name = explorer::title(nesso));
    let open = |nesso: &mut Nesso, at| nesso.commands.menu = Some(at);
    Some(menu_button(theme, &label, open).key(MENU))
}

fn start(request: Request) -> impl Fn(&mut Nesso, &mut Tx) {
    move |nesso, tx| {
        nesso.commands.menu = None;
        handle(nesso, Event::Start(request.clone()), tx);
    }
}

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let Phase::Asking(Request {
        command, params, ..
    }) = &nesso.commands.phase
    else {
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
        .focus_return(MENU)
        .on_close_tx(close)
        .build(theme, overlays);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_reply_from_after_reset_reaches_the_new_request() {
        let mut ui = crate::app(crate::settings::Settings::default())
            .headless_runtime((900.0, 640.0), rune::Env::new(false, 1.0));
        ui.update(|nesso, tx| {
            let old = chosen(nesso.commands.attempts.current());
            nesso.commands.reset();
            let current = chosen(nesso.commands.attempts.current());
            nesso.commands.phase = Phase::Saving(Contents::Text("new file".into()));

            old(nesso, Ok(None), tx);
            assert!(matches!(nesso.commands.phase, Phase::Saving(_)));
            current(nesso, Ok(None), tx);
            assert!(matches!(nesso.commands.phase, Phase::Idle));
        });
    }
}
