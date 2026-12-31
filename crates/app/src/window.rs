//! The state of the window, and the document from opening to closing.

use crate::{
    agents::{self, Agents},
    backups::Backups,
    center,
    clipboard::{self, Clipboard},
    colors::{self, Picker},
    commands::{self, Commands},
    details::{self, Details},
    explorer::{self, Explorer},
    folders::Folders,
    graph::{self, Graph},
    import::{self, Importing},
    messages::{self, About, Done, Question, explain},
    news::{self, News},
    opening,
    plugins::{self, Handled, Handlers},
    remembered,
    search::{self, Search},
    settings::{self, Settings},
    sync::{self, Sync},
    updates::Updates,
    zoom::{self, Zoom},
};
use nesso_core::{Document, Name};
use nesso_host::{
    Caller, Error, Plugins, Sources,
    cli::listen,
    person,
    storage::{
        Backup, Problems, Recovery, Storage, recovery, restore, start_from_empty, when_free,
    },
};
use nesso_ui::components::context_menu::PopupMenu;
use nesso_ui::components::icon_button::icon_button;
use nesso_ui::components::panel_header::{HEIGHT, after_button, window_header};
use nesso_ui::components::scene::Camera;
use nesso_ui::components::split_view::{PaneState, pane, split_view};
use nesso_ui::{Theme, root, t, theme, tooltips};
use rune::machine::Effects;
use rune::{
    AppHandle, Chord, ChordKey, ChordMod, Cx, El, Icon, Key, KeyEvent, Mods, QuitReason,
    QuitResponse, Tx, WindowPlacement, col, el, row,
};
use serde_json::{Value as Json, json};
use std::{
    collections::BTreeSet,
    mem,
    path::{Path, PathBuf},
    rc::Rc,
    time::SystemTime,
};

pub struct Nesso {
    pub phase: Phase,
    pub handle: AppHandle<Nesso>,
    pub explorer: Explorer,
    pub sidebar: PaneState,
    pub details: Details,
    pub graph: Graph,
    /// Of the map.
    pub camera: Rc<Camera>,
    pub question: Option<Question>,
    pub picker: Picker,
    pub search: Search,
    pub import: Importing,
    pub commands: Commands,
    pub done: Option<Done>,
    pub agents: Agents,
    pub clipboard: Clipboard,
    pub settings: Settings,
    pub backups: Backups,
    pub sync: Sync,
    pub problems: Problems,
    /// Those of the open document. Shared, because a command of theirs changes the rest of this.
    pub plugins: Rc<Plugins>,
    pub folders: Folders,
    pub handlers: Handlers,
    /// The menu that Rune asks for, only where the system has none.
    pub popup: Option<PopupMenu>,
    /// Why the last change wasn't made.
    pub refused: Option<String>,
    /// Where to remember the window. None in a scene, which leaves no trace.
    pub folder: Option<PathBuf>,
    /// The folder of a scene.
    pub scene: Option<PathBuf>,
    /// Where the window is, or was before full screen.
    pub place: Option<WindowPlacement>,
    pub zoom: Zoom,
    /// The view of the open project, the first until the person chooses.
    pub view: Option<String>,
    pub updates: Updates,
    pub news: News,
    /// Until when the logo covers the window.
    pub logo: Option<f64>,
}

pub enum Phase {
    Opening,
    Open(Box<Storage>),
    NotOpen(NotOpen),
    /// The storage is with the task that closes it.
    Closing,
    /// Nothing is left to save: the app quits, or an update takes its place first.
    Closed,
    /// The same while working on a backup or on sync. Then it closes, if the person has asked
    /// meanwhile and it worked. `plugins` is whether to enable them again after it.
    Working {
        close: bool,
        plugins: bool,
    },
}

/// Why the document isn't open, and what can replace it, if that helps.
pub type NotOpen = (Error, Option<Box<Recovery>>);

pub struct Restored {
    pub backup: Backup,
    /// The types whose records are still those of now.
    pub stay: BTreeSet<Name>,
    /// Not if the document already was as in the backup.
    pub changed: bool,
}

/// What to open.
pub enum Start {
    Document,
    Backup(PathBuf),
    Empty,
}

/// Opening and closing each have one answer at a time, so a late one can't be taken for another.
pub enum Event {
    Opened(Result<Box<Storage>, NotOpen>),
    Replace(Start),
    Restore(Backup),
    /// Or what went wrong, if nothing changed.
    Restored(Box<Storage>, Result<Restored, Error>),
    Sync(sync::Work),
    Synced(Box<Storage>, sync::Result),
    Close,
    Closed(Result<(), (Box<Storage>, Error)>),
    /// The update that the app closed for didn't start.
    Reopen(PathBuf),
}

enum Effect {
    Open(PathBuf, Start),
    Show,
    Restore(Box<Storage>, Backup),
    ShowRestored(Result<Restored, Error>, bool),
    Sync(Box<Storage>, sync::Work),
    ShowSynced(sync::Result, bool, bool),
    Save(Box<Storage>),
    WarnUnsaved(Error),
    Quit,
}

fn step(phase: &mut Phase, event: Event) -> Effects<Effect> {
    let (next, effects) = match (mem::replace(phase, Phase::Closing), event) {
        (Phase::Opening, Event::Opened(Ok(storage))) => {
            (Phase::Open(storage), Effects::one(Effect::Show))
        }
        (Phase::Opening, Event::Opened(Err(why))) => (Phase::NotOpen(why), Effects::none()),
        (Phase::NotOpen((_, Some(recovery))), Event::Replace(start)) => {
            let open = Effect::Open(recovery.folder, start);
            (Phase::Opening, Effects::one(open))
        }
        (Phase::Open(storage), Event::Restore(backup)) => (
            Phase::Working {
                close: false,
                plugins: false,
            },
            Effects::one(Effect::Restore(storage, backup)),
        ),
        (Phase::Open(storage), Event::Sync(work)) => (
            Phase::Working {
                close: false,
                plugins: false,
            },
            Effects::one(Effect::Sync(storage, work)),
        ),
        (Phase::Working { plugins, .. }, Event::Close) => {
            let close = true;
            (Phase::Working { close, plugins }, Effects::none())
        }
        (Phase::Working { close: true, .. }, Event::Restored(storage, Ok(_)))
        | (Phase::Open(storage), Event::Close) => {
            (Phase::Closing, Effects::one(Effect::Save(storage)))
        }
        // If it failed, also when closing: the person would believe it worked.
        (Phase::Working { plugins, .. }, Event::Restored(storage, done)) => (
            Phase::Open(storage),
            Effects::one(Effect::ShowRestored(done, plugins)),
        ),
        (Phase::Working { close, plugins }, Event::Synced(storage, done)) => {
            let close = close && matches!(done, Ok(None));
            (Phase::Open(storage), Effects::one(Effect::ShowSynced(done, plugins, close)))
        }
        (Phase::Closing, Event::Closed(Err((storage, error)))) => (
            Phase::Open(storage),
            Effects::one(Effect::WarnUnsaved(error)),
        ),
        (Phase::Closing, Event::Closed(Ok(())))
        // Until it is open, there is nothing to lose: replacing it can stop anywhere.
        | (Phase::Opening | Phase::NotOpen(_), Event::Close) => {
            (Phase::Closed, Effects::one(Effect::Quit))
        }
        // An update asks again once it is ready to take the place of the app.
        (Phase::Closed, Event::Close) => (Phase::Closed, Effects::one(Effect::Quit)),
        (Phase::Closed, Event::Reopen(folder)) => {
            let open = Effect::Open(folder, Start::Document);
            (Phase::Opening, Effects::one(open))
        }
        (phase, _) => (phase, Effects::none()),
    };
    *phase = next;
    effects
}

impl Nesso {
    pub fn new(handle: AppHandle<Self>, settings: Settings) -> Self {
        let camera = Rc::<Camera>::default();
        let handlers = Handlers::default();
        Self {
            phase: Phase::Opening,
            handle,
            explorer: Explorer::new(),
            sidebar: pane(260.0),
            details: Details::new(),
            graph: Graph::new(),
            question: None,
            picker: Picker::default(),
            search: Search::default(),
            import: Importing::default(),
            commands: Commands::default(),
            done: None,
            agents: Agents::default(),
            clipboard: Clipboard::default(),
            settings,
            backups: Backups::default(),
            sync: Sync::default(),
            problems: Problems::default(),
            plugins: Rc::new(plugins::none(camera.clone(), handlers.clone())),
            folders: Folders::default(),
            handlers,
            popup: None,
            camera,
            refused: None,
            folder: None,
            scene: None,
            place: None,
            zoom: Zoom::default(),
            view: None,
            updates: Updates::default(),
            news: News::default(),
            logo: None,
        }
    }

    /// Where an open document is, and the settings.
    pub fn data_folder(&self) -> PathBuf {
        let folder = self.folder.as_ref().or(self.scene.as_ref());
        folder.expect("an open document has a folder").clone()
    }

    pub fn document(&self) -> Option<&Document> {
        match &self.phase {
            Phase::Open(storage) => Some(storage.document()),
            _ => None,
        }
    }

    /// One keeps the keys for itself.
    pub fn has_dialog(&self) -> bool {
        self.question.is_some()
            || self.picker.is_open()
            || self.search.list.is_open()
            || self.import.phase.is_open()
            || self.settings.page.is_some()
            || self.news.is_open
            || matches!(self.commands.phase, commands::Phase::Asking(_))
    }

    pub fn has_menu(&self) -> bool {
        let menus = [self.details.menu, self.commands.menu];
        menus.iter().any(Option::is_some)
            || self.explorer.menu.is_some()
            || self.popup.as_ref().is_some_and(PopupMenu::is_open)
    }

    /// `window` is what it remembers.
    pub fn open(&mut self, folder: Result<PathBuf, Error>, window: &Json) {
        self.folder = folder.as_ref().ok().cloned();
        remembered::apply(self, window);
        self.load(folder, Start::Document);
    }

    fn load(&self, folder: Result<PathBuf, Error>, start: Start) {
        let handle = self.handle.clone();
        let agents = self.handle.clone();
        let folders = self.settings.choices.folders.clone();
        let open = move || {
            let folders = folders.into_iter();
            let files = folders.map(|(id, agreed)| (id, agreed.read())).collect();
            handle.update(|nesso, _| nesso.folders.files = files);
            let folder = folder.map_err(|error| (error, None));
            Event::Opened(folder.and_then(|folder| {
                let storage = load(&folder, start, show_problems(handle))?;
                let arrived = move |command, access| {
                    agents.update(move |nesso, tx| agents::run(nesso, command, access, tx));
                };
                if let Err(error) = listen(&folder, plugins::with_themes, arrived) {
                    // The window works all the same.
                    eprintln!("agents can't reach Nesso: {error}");
                }
                Ok(storage)
            }))
        };
        self.work("open document", open, Self::handle);
    }

    /// Does it off the UI thread, and then handles its event.
    pub fn work<E: Send + 'static>(
        &self,
        name: &str,
        work: impl FnOnce() -> E + Send + 'static,
        handle_event: fn(&mut Self, E, &mut Tx),
    ) {
        let handle = self.handle.clone();
        let task = move || {
            let event = work();
            handle.update(move |nesso, tx| handle_event(nesso, event, tx));
        };
        rune::task::spawn(name, task).expect("the system has a thread to give");
    }

    pub fn handle(&mut self, event: Event, tx: &mut Tx) {
        for effect in step(&mut self.phase, event) {
            self.apply(effect, tx);
        }
        // An update that waits for the app to close must know that it won't.
        if !matches!(
            self.phase,
            Phase::Closing | Phase::Closed | Phase::Working { close: true, .. }
        ) {
            tx.cancel_quit();
        }
    }

    fn apply(&mut self, effect: Effect, tx: &mut Tx) {
        match effect {
            Effect::Open(folder, start) => self.load(Ok(folder), start),
            Effect::Show => {
                self.start(plugins::bundled());
                sync::watch(self);
            }
            Effect::Restore(storage, backup) => {
                let restore = move || {
                    let mut storage = storage;
                    let before = storage.changes();
                    let done = storage.go_back(&backup.path).map(|stay| Restored {
                        backup,
                        stay,
                        changed: storage.changes() != before,
                    });
                    Event::Restored(storage, done)
                };
                self.work("restore backup", restore, Self::handle);
            }
            Effect::ShowRestored(done, plugins) => {
                // Otherwise one that its old records stopped would start, which drops the step.
                if plugins {
                    self.enable_plugins(plugins::bundled());
                }
                match done {
                    Ok(restored) => {
                        self.show();
                        messages::show(self, messages::restored(self, &restored), tx);
                    }
                    Err(error) => {
                        // The document is the same: what was written meanwhile stays.
                        self.show_changes();
                        self.refused = Some(explain(&error, About::Document));
                    }
                }
            }
            Effect::Sync(mut storage, action) => {
                let work = move || {
                    let done = action.run(&mut storage);
                    Event::Synced(storage, done)
                };
                self.work("shared folder", work, Self::handle);
            }
            Effect::ShowSynced(done, plugins, close) => {
                if plugins {
                    self.enable_plugins(plugins::bundled());
                }
                self.show_changes();
                sync::complete(self, done, tx);
                if close {
                    self.quit(QuitReason::User, tx);
                }
            }
            Effect::Save(storage) => {
                self.work("close document", self.closing(storage), Self::handle);
            }
            Effect::WarnUnsaved(error) => {
                self.question = Some(Question::Unsaved(explain(&error, About::Document)));
            }
            Effect::Quit => tx.quit(),
        }
    }

    /// What closes the document, remembering the window first.
    fn closing(&self, storage: Box<Storage>) -> impl FnOnce() -> Event + Send + use<> {
        let folder = self.folder.clone();
        let window = remembered::collect(self);
        move || {
            // If it fails, the window opens as the time before.
            folder.and_then(|folder| remembered::write(&folder, &window).ok());
            Event::Closed(storage.close())
        }
    }

    /// Goes back to a backup, after saving what is being written.
    pub fn restore(&mut self, backup: Backup, tx: &mut Tx) {
        colors::close(self, tx);
        explorer::finish_rename(self);
        self.settings.page = None;
        if !details::finish_edit(self) {
            return;
        }
        // What has started is about the document of before.
        agents::drop_waiting(self);
        self.commands.reset();
        self.clipboard = Clipboard::default();
        self.done = None;
        self.refused = None;
        self.handle(Event::Restore(backup), tx);
    }

    pub fn sync(&mut self, work: sync::Work, tx: &mut Tx) {
        agents::drop_waiting(self);
        if matches!(work, sync::Work::Link(..)) {
            self.commands.reset();
            self.clipboard = Clipboard::default();
        }
        self.done = None;
        self.refused = None;
        self.handle(Event::Sync(work), tx);
    }

    /// Closing the window comes here too. The answer is no until everything is on disk.
    pub fn quit(&mut self, reason: QuitReason, tx: &mut Tx) -> QuitResponse {
        colors::close(self, tx);
        let renamed = explorer::finish_rename(self);
        let edited = details::finish_edit(self);
        if !(renamed && edited) && matches!(self.phase, Phase::Open(_)) && !reason.is_session_end()
        {
            tx.cancel_quit();
            return QuitResponse::Defer;
        }
        let effects = match step(&mut self.phase, Event::Close) {
            // Saying no to the system would cancel the logout, so this one time the window waits.
            Effects::One(Effect::Save(storage)) if reason.is_session_end() => {
                let closed = self.closing(storage)();
                step(&mut self.phase, closed)
            }
            effects => effects,
        };
        for effect in effects {
            if matches!(effect, Effect::Quit) {
                return QuitResponse::Quit;
            }
            self.apply(effect, tx);
        }
        QuitResponse::Defer
    }

    /// Runs a command for the person, and shows its result, or why it was refused.
    pub fn run(&mut self, command: &str, params: Json) -> Option<Json> {
        let plugins = self.plugins.clone();
        self.change(|storage, person| plugins.run(command, params, person, storage))
    }

    /// The same for a change made of several commands.
    pub fn change(
        &mut self,
        change: impl FnOnce(&mut Storage, &Caller) -> Result<Json, Error>,
    ) -> Option<Json> {
        // First what is being written, so that undo goes back in the right order.
        details::finish_edit(self).then(|| self.commit(change))?
    }

    /// The same without saving first what is being written in the panel.
    pub fn commit(
        &mut self,
        change: impl FnOnce(&mut Storage, &Caller) -> Result<Json, Error>,
    ) -> Option<Json> {
        // Showing the change would lose what is being written in the explorer.
        if matches!(self.phase, Phase::Open(_)) && !explorer::finish_rename(self) {
            return None;
        }
        let Phase::Open(storage) = &mut self.phase else {
            self.refused = Some(t!("error.closing").into());
            return None;
        };
        match change(storage, &person()) {
            Ok(answer) => {
                self.refused = None;
                // Its "Undo" would now undo this change.
                self.done = None;
                self.show();
                Some(answer)
            }
            Err(error) => {
                self.refused = Some(explain(&error, About::Document));
                None
            }
        }
    }

    /// Shows the document just opened, with these plugins.
    pub fn start(&mut self, files: impl IntoIterator<Item = Sources>) {
        self.enable_plugins(files);
        self.show();
    }

    /// They read their texts only now. Then come those in a folder. While it goes back to a backup,
    /// it waits.
    pub fn enable_plugins(&mut self, files: impl IntoIterator<Item = Sources>) {
        if let Phase::Open(storage) = &mut self.phase {
            let mut plugins = plugins::none(self.camera.clone(), self.handlers.clone());
            plugins.off.clone_from(&self.settings.choices.off);
            for plugin in files {
                if let Err(error) = plugins.enable(plugin, storage) {
                    self.refused = Some(explain(&error, About::Document));
                }
            }
            for (id, agreed) in &self.settings.choices.folders {
                let Some(files) = self.folders.files.get(id) else {
                    continue;
                };
                let loaded = plugins.load(id, agreed, files.clone(), storage);
                if let Err(error) = loaded
                    .as_ref()
                    .map_err(|error| explain(error, About::Document))
                    && !plugins.off.contains(id)
                {
                    self.refused = Some(error);
                }
            }
            self.plugins = Rc::new(plugins);
        } else if let Phase::Working { plugins, .. } = &mut self.phase {
            *plugins = true;
        }
    }

    pub fn show(&mut self) {
        self.show_document(false);
    }

    /// Shows what someone else changed, keeping unsaved drafts of the same record.
    pub fn show_changes(&mut self) {
        self.show_document(true);
    }

    fn show_document(&mut self, keep_drafts: bool) {
        if let Phase::Open(storage) = &self.phase {
            self.explorer.show(storage.document());
            self.show_details(keep_drafts);
        }
    }

    pub fn show_details(&mut self, keep_drafts: bool) {
        if let Phase::Open(storage) = &self.phase {
            let open = self.explorer.open.as_deref();
            self.details.show(storage.document(), open, keep_drafts);
            self.graph.show(storage.document(), &self.details, open);
        }
    }
}

/// Shows in the window that saving starts or stops failing.
fn show_problems(handle: AppHandle<Nesso>) -> impl Fn(&Problems) + Clone + Send + 'static {
    move |problems| {
        let problems = problems.clone();
        handle.update(|nesso, _| nesso.problems = problems);
    }
}

/// If replacing the document fails, it is opened as it is now, which tells what can still be done.
pub fn load(
    folder: &Path,
    start: Start,
    on_problems: impl Fn(&Problems) + Clone + Send + 'static,
) -> Result<Box<Storage>, NotOpen> {
    // A command in a terminal can have the document for a moment.
    let mut replaced = Ok(());
    let opened = when_free(|| {
        replaced = match &start {
            Start::Document => Ok(()),
            Start::Backup(backup) => restore(folder, backup, now()),
            Start::Empty => start_from_empty(folder, now()),
        };
        Storage::open(folder, now, on_problems.clone())
    });
    match opened {
        Ok(storage) => Ok(Box::new(storage)),
        Err(error) => Err(match recovery(folder, &error) {
            Ok(recovery) => (replaced.err().unwrap_or(error), recovery.map(Box::new)),
            Err(error) => (error, None),
        }),
    }
}

pub fn now() -> i64 {
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    time.map_or(0, |time| time.as_millis() as i64)
}

/// Before each frame. Returns whether to draw the window again.
pub fn poll(nesso: &mut Nesso, now: f64, tx: &mut Tx) -> bool {
    let toast = messages::poll(nesso, now);
    let picker = colors::poll(nesso, tx);
    let logo = opening::poll(nesso, now, tx);
    let sync = sync::poll(nesso, tx);
    graph::poll(nesso, tx) || toast || picker || logo || sync
}

/// Before the field that has the focus.
pub fn on_key_capture(nesso: &mut Nesso, key: &KeyEvent, tx: &mut Tx) -> bool {
    match &mut nesso.popup {
        Some(popup) if popup.is_open() => popup.press_key(&key.key, tx),
        // The key that closed the menu is still held: the field would take it as a new one.
        Some(_) if tx.key_repeat() => {}
        _ => {
            nesso.popup = None;
            return false;
        }
    }
    true
}

pub fn on_key(nesso: &mut Nesso, key: &KeyEvent, tx: &mut Tx) -> bool {
    nesso.logo = None;
    if zoom::on_key(nesso, key, tx) {
        return true;
    }
    if nesso.has_dialog() || !matches!(nesso.phase, Phase::Open(_)) {
        return false;
    }
    if key.is_command('k') {
        search::open(nesso);
        return true;
    }
    if key.is_command(',') {
        settings::open(nesso, tx);
        return true;
    }
    if key.is_command('l') {
        search::connect_to(nesso);
        return true;
    }
    if key.is_command('a') {
        details::select_all(nesso);
        return true;
    }
    if key.is_command('z') {
        let command = if key.mods.shift {
            "history.redo"
        } else {
            "history.undo"
        };
        nesso.run(command, json!({}));
        return true;
    }
    let menu = nesso.has_menu();
    if key.is_command('c') && !menu {
        return clipboard::copy(nesso, tx);
    }
    if key.is_command('x') && !menu {
        return clipboard::cut(nesso, tx);
    }
    if key.is_command('v') && !menu {
        return clipboard::paste(nesso, tx);
    }
    // A menu leaves the letters that none of its items starts with.
    if let Key::Text(letter) = &key.key
        && !menu
    {
        let letter = letter.to_ascii_uppercase();
        if letter == "F" {
            show_all(nesso);
            return true;
        }
        let pressed = letter.parse().ok().filter(|_| key.mods == Mods::NONE);
        if pressed.is_some_and(|key| press_button(nesso, key, tx)) {
            return true;
        }
    }
    if key.key != Key::Escape {
        return details::on_key(nesso, &key.key, tx);
    }
    // What the app has to close comes first.
    clipboard::give_up(nesso, tx)
        || details::on_key(nesso, &key.key, tx)
        || !menu && press_button(nesso, plugins::ESCAPE, tx)
}

/// The one of a plugin that this key presses, if it is on screen.
fn press_button(nesso: &mut Nesso, key: char, tx: &mut Tx) -> bool {
    let press = plugins::handler(nesso, Handled::Key(key));
    // Holding the key would press again, even what took the place of the button.
    if let Some(press) = press.as_ref().filter(|_| !tx.key_repeat()) {
        press.run(nesso, tx, Vec::new());
    }
    press.is_some()
}

/// On the map or on the graph.
pub fn show_all(nesso: &mut Nesso) {
    match nesso.explorer.open {
        Some(_) => nesso.camera.show_all(),
        None => nesso.graph.show_all(),
    }
}

/// How a shortcut is written on this system.
pub fn shortcut(letter: char) -> String {
    Chord::new(ChordKey::Char(letter))
        .with(ChordMod::Primary)
        .label()
}

/// Hides or shows a panel. It is in the header of the panel, or in that of the center at the same
/// place while the panel is hidden. `label` is what pressing it does now.
pub fn panel_button(
    theme: &'static Theme,
    icon: &'static Icon,
    label: &str,
    pane: fn(&mut Nesso) -> &mut PaneState,
) -> El {
    let toggle = move |nesso: &mut Nesso, tx: &mut Tx| {
        pane(nesso).toggle();
        // To the one that takes its place.
        tx.focus_when_shown(icon.name, tx.by_keys());
    };
    let button = icon_button(icon, label).on_press(toggle);
    button.build(theme).key(icon.name)
}

pub fn view(nesso: &Nesso, cx: &mut Cx<Nesso>) -> El {
    // When a button goes away, its focus would go to another one, and Space would press that.
    cx.no_focus_rescue();
    let zoom = nesso.zoom.factor();
    cx.zoom(zoom);
    cx.titlebar_height(HEIGHT * zoom);
    let dark = nesso.settings.choices.dark;
    let theme = theme(dark.unwrap_or(cx.system_dark()));
    #[cfg(windows)]
    cx.caption_color(theme.c.icon_muted);
    cx.help_look(tooltips(theme));
    let mut overlays = Vec::new();
    let system = cx.chrome_insets();
    // The map and the graph each start and end on their own.
    let key = match nesso.explorer.open {
        Some(_) => "project",
        None => "graph",
    };
    let main = |(start, end), title, actions: Vec<El>, content: Option<El>| {
        col()
            .w_full()
            .h_full()
            // Between two wide panels there can be less room than the header needs.
            .clip_rounded(0.0)
            .child(window_header(theme, (start, end), title, actions))
            .children(content.map(|content| {
                // The lines beside the panels are under it, so it leaves them room.
                let content = col().px(1.0).child(content.grow(1.0));
                content.key(key).w_full().grow(1.0).min_h(0.0)
            }))
    };
    overlays.push(messages::toasts(nesso, theme, cx.window_size()));
    let window = match &nesso.phase {
        Phase::Opening => el(),
        Phase::NotOpen(why) => {
            let why = messages::not_open(theme, why);
            main(
                (system.leading, system.trailing),
                el(),
                Vec::new(),
                Some(why),
            )
        }
        Phase::Open(_) | Phase::Closing | Phase::Closed | Phase::Working { .. } => {
            search::view(nesso, theme, &mut overlays);
            import::view(nesso, theme, &mut overlays);
            commands::view(nesso, theme, &mut overlays);
            colors::view(nesso, theme, &mut overlays);
            settings::view(nesso, theme, &mut overlays);
            news::view(nesso, theme, &mut overlays);
            let side = explorer::view(nesso, theme, system.leading, &mut overlays);
            let panel = details::view(nesso, theme, system.trailing, &mut overlays);
            let (mut actions, content) = if nesso.explorer.open.is_some() {
                (
                    center::actions(nesso, theme),
                    center::view(nesso, theme, &mut overlays),
                )
            } else if nesso.explorer.empty {
                (Vec::new(), Some(explorer::first_launch(theme)))
            } else {
                let graph = graph::view(nesso, theme);
                (center::actions(nesso, theme), Some(graph))
            };
            actions.extend(commands::menu(nesso, theme, &mut overlays));
            // In a row, the tabs stay as wide as their names. Without room, they are cut.
            let mut title = row().clip_x().children(center::tabs(nesso, theme));
            // Next to a hidden panel the header reaches the edge of the window.
            let (mut start, mut end) = (0.0, system.trailing);
            if !nesso.sidebar.is_open() {
                start = system.leading;
                title = after_button(explorer::toggle(nesso, theme), title);
            }
            if panel.is_some() {
                if nesso.details.pane.is_open() {
                    end = 0.0;
                } else {
                    actions.push(details::panel_toggle(nesso, theme));
                }
            }
            let center = main((start, end), title, actions, content);
            let mut split = split_view(center)
                .sidebar(&nesso.sidebar, |nesso: &mut Nesso| &mut nesso.sidebar, side)
                .region_labels(t!("explorer"), t!("details"))
                .grip_labels(t!("explorer.resize"), t!("details.resize"));
            if let Some(panel) = panel {
                let pane = &nesso.details.pane;
                split = split.inspector(pane, |nesso: &mut Nesso| &mut nesso.details.pane, panel);
            }
            split.build(theme)
        }
    };
    // Over everything: it can come while another dialog is open.
    messages::question(nesso, theme, &mut overlays);
    if let Some(popup) = &nesso.popup {
        popup.build(cx, theme, &mut overlays, |nesso| nesso.popup.as_mut());
    }
    opening::view(nesso, theme, &mut overlays);
    if let Some(at) = nesso.plugins.next_draw() {
        cx.wake_at_unix(at);
    }
    root(window.fill(theme.c.bg_base), overlays)
}

#[cfg(test)]
mod tests;
