//! The page of the settings about the backups: where they go, a copy anywhere, and going back to
//! one of them.

use crate::{
    commands::for_a_file,
    messages::{self, About, Question, explain},
    window::{Nesso, Phase as Document, now},
};
use nesso_host::{
    Error,
    storage::{Backup, backup_folder, backups},
};
use nesso_ui::components::button::{Button, ButtonVariant};
use nesso_ui::components::settings::{heading, rows, setting, setting_with};
use nesso_ui::{
    Theme,
    language::{day, recent},
    t,
};
use rune::machine::Effects;
use rune::{El, FileDialogOptions, FileDialogResult, Tx, col, text};
use std::{
    env, mem,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct Backups {
    phase: Phase,
    pub shown: Option<Shown>,
}

#[cfg(test)]
impl Backups {
    pub fn is_idle(&self) -> bool {
        matches!(self.phase, Phase::Idle)
    }
}

/// What the page says, or why it can't.
pub struct Shown {
    folder: Result<PathBuf, Error>,
    copies: Result<Vec<Backup>, Error>,
}

impl Shown {
    pub fn read(folder: &Path) -> Self {
        Self {
            folder: backup_folder(folder),
            copies: backups(folder),
        }
    }
}

/// One thing at a time, so no answer can be taken for another.
#[derive(Default)]
pub enum Phase {
    #[default]
    Idle,
    /// In the system's dialog.
    Choosing(Wanted),
    /// Off the UI thread, reading again in the end what the page shows.
    Working,
}

#[derive(Clone, Copy)]
pub enum Wanted {
    /// Where the backups go.
    Folder,
    Copy,
}

pub enum Event {
    /// The page is on screen.
    Open,
    Press(Wanted),
    /// None if the person gave up.
    Chosen(Result<Option<PathBuf>, String>),
    /// With what to say about it, if it went well.
    Done(Shown, Result<Option<String>, Error>),
}

pub enum Effect {
    Ask(Wanted),
    Work(Option<(Wanted, PathBuf)>),
    Show(Shown),
    Say(String),
    Refuse(String),
}

pub fn step(phase: &mut Phase, event: Event) -> Effects<Effect> {
    let (next, effects) = match (mem::take(phase), event) {
        (Phase::Idle, Event::Open) => (Phase::Working, Effects::one(Effect::Work(None))),
        (Phase::Idle, Event::Press(wanted)) => {
            (Phase::Choosing(wanted), Effects::one(Effect::Ask(wanted)))
        }
        (Phase::Choosing(_), Event::Chosen(Ok(None))) => (Phase::Idle, Effects::none()),
        (Phase::Choosing(wanted), Event::Chosen(Ok(Some(path)))) => {
            let work = Effect::Work(Some((wanted, path)));
            (Phase::Working, Effects::one(work))
        }
        (Phase::Choosing(_), Event::Chosen(Err(reason))) => {
            let why = t!("error.no-file-chooser", reason = reason);
            (Phase::Idle, Effects::one(Effect::Refuse(why)))
        }
        (Phase::Working, Event::Done(shown, done)) => {
            let after = match done {
                Ok(said) => said.map(Effect::Say),
                Err(error) => Some(Effect::Refuse(explain(&error, About::Document))),
            };
            let effects = [Effect::Show(shown)].into_iter().chain(after);
            (Phase::Idle, Effects::Many(effects.collect()))
        }
        (phase, _) => (phase, Effects::none()),
    };
    *phase = next;
    effects
}

pub fn handle(nesso: &mut Nesso, event: Event, tx: &mut Tx) {
    if matches!(event, Event::Press(_)) {
        nesso.refused = None;
    }
    for effect in step(&mut nesso.backups.phase, event) {
        match effect {
            Effect::Ask(Wanted::Folder) => {
                let shown = nesso.backups.shown.as_ref();
                let options = FileDialogOptions {
                    directory: shown.and_then(|shown| shown.folder.clone().ok()),
                    ..FileDialogOptions::new()
                };
                tx.open_folder(options, chosen);
            }
            Effect::Ask(Wanted::Copy) => {
                let name = for_a_file(&format!("Nesso {}.db", day(now())));
                let options = FileDialogOptions {
                    file_name: Some(name),
                    ..FileDialogOptions::new()
                };
                tx.save_file(options, chosen);
            }
            Effect::Work(what) => work(nesso, what),
            Effect::Show(shown) => nesso.backups.shown = Some(shown),
            Effect::Say(said) => messages::say(nesso, said, false, tx),
            Effect::Refuse(why) => nesso.refused = Some(why),
        }
    }
}

fn chosen(nesso: &mut Nesso, path: FileDialogResult, tx: &mut Tx) {
    let path = path.map_err(|error| error.to_string());
    handle(nesso, Event::Chosen(path), tx);
}

fn work(nesso: &mut Nesso, what: Option<(Wanted, PathBuf)>) {
    let Document::Open(storage) = &nesso.phase else {
        // It closed while the person was choosing.
        nesso.backups.phase = Phase::Idle;
        return;
    };
    let mut said = None;
    let answer = what.map(|(wanted, path)| match wanted {
        Wanted::Folder => storage.choose_backup_folder(path),
        Wanted::Copy => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            said = Some(t!("notice.saved", name = name));
            storage.save_copy(path)
        }
    });
    let folder = nesso.data_folder();
    let work = move || {
        let done = answer.map_or(Ok(()), |answer| {
            answer.recv().expect("the storage always answers")
        });
        Event::Done(Shown::read(&folder), done.map(|()| said))
    };
    nesso.work("backups", work, handle);
}

pub fn view(nesso: &Nesso, theme: &'static Theme, _: &mut Vec<El>) -> El {
    let Backups { phase, shown } = &nesso.backups;
    let busy = !matches!(phase, Phase::Idle) || !matches!(nesso.phase, Document::Open(_));
    let button = |label, wanted| {
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .aria_disabled(busy)
            .on_press(move |nesso: &mut Nesso, tx: &mut Tx| handle(nesso, Event::Press(wanted), tx))
            .build(theme)
    };
    let line = |line: &str| text(line.to_owned()).font(theme.ty.ui).wrap();

    let folder = shown.as_ref().and_then(|shown| shown.folder.as_ref().ok());
    let folder = folder.map(|path| in_home(path));
    let name = t!("backups.folder");
    let change = button(t!("backups.change"), Wanted::Folder);
    let change = change.label(format!("{name}: {}", t!("backups.change")));
    let folder = setting_with(theme, name, folder.as_deref().unwrap_or_default(), change);
    let copy = button(t!("backups.save"), Wanted::Copy);
    let copy = setting(theme, t!("backups.anywhere"), copy);

    let copies = match shown.as_ref().map(|shown| &shown.copies) {
        None => None,
        Some(Err(error)) => {
            let why = explain(error, About::Document);
            Some(line(&why).color(theme.c.text_base))
        }
        Some(Ok(copies)) if copies.is_empty() => {
            Some(line(t!("backups.none")).color(theme.c.text_muted))
        }
        Some(Ok(copies)) => {
            let now = now();
            let copies = copies.iter().map(|backup| {
                let date = capitalized(&recent(backup.date, now));
                let restore = Button::new(t!("restore"))
                    .variant(ButtonVariant::Ghost)
                    .aria_disabled(busy)
                    .on_press({
                        let backup = backup.clone();
                        move |nesso: &mut Nesso| {
                            nesso.question = Some(Question::Restore(backup.clone()));
                        }
                    });
                let restore = restore.build(theme).key(restore_key(backup));
                setting(
                    theme,
                    &date,
                    restore.label(format!("{}: {date}", t!("restore"))),
                )
            });
            Some(rows(theme, copies))
        }
    };
    let title = heading(theme, t!("settings.backups"));
    let what = line(t!("backups.what")).color(theme.c.text_base);
    let subtitle = text(t!("backups.copies")).font(theme.ty.ui);
    let subtitle = subtitle.color(theme.c.text_muted).role("heading");
    let copies = col().gap(4.0).child(subtitle).children(copies);
    col().children([title, what, rows(theme, [folder, copy]), copies])
}

/// The key of the button that restores this one.
pub fn restore_key(backup: &Backup) -> String {
    format!("restore-{}", backup.date)
}

/// The home as `~`, or it would take the room of what comes after.
pub fn in_home(path: &Path) -> String {
    #[cfg(windows)]
    let path = windows_path(path);
    #[cfg(windows)]
    let path = Path::new(&path);
    let home = env::home_dir();
    #[cfg(windows)]
    let home = home.map(|path| PathBuf::from(windows_path(&path)));
    match home.and_then(|home| Some(path.strip_prefix(home).ok()?.display().to_string())) {
        Some(rest) => format!("~/{rest}"),
        None => path.display().to_string(),
    }
}

#[cfg(windows)]
fn windows_path(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    if let Some(share) = path.strip_prefix("//?/UNC/") {
        return format!("//{share}");
    }
    path.strip_prefix("//?/").unwrap_or(&path).to_owned()
}

/// As at the start of a line.
fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

#[cfg(test)]
mod tests;
