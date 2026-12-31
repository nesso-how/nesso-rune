//! The `nesso` program: the window or, with a command, the CLI. MCP comes later.

mod agents;
mod backups;
mod center;
mod cli;
mod clipboard;
mod colors;
mod commands;
mod components;
mod connections;
mod details;
mod explorer;
mod filter;
mod filter_panel;
mod folders;
mod graph;
mod import;
mod layout;
mod messages;
mod news;
mod opening;
mod plugins;
mod remembered;
mod scenes;
mod search;
mod settings;
mod sync;
mod trial;
mod updates;
mod window;
mod zoom;

use messages::{About, explain};
use nesso_host::{
    Choices,
    cli::unknown_option,
    storage::{data_folder, previous_folder},
};
use nesso_ui::components::context_menu::PopupMenu;
use nesso_ui::components::panel_header;
use nesso_ui::{FAMILIES, FONTS, language};
use rune::{App, AppSpec, Titlebar, tooling::Args};
use settings::Settings;
use std::{env, process::ExitCode};
use updates::Updates;
use window::Nesso;

fn app(settings: Settings) -> App<Nesso> {
    let app = App::new(AppSpec {
        // Both panels at their first widths, and 320 points for the tabs and buttons of the center.
        min_size: Some((900.0, 480.0)),
        scenes: scenes::SCENES,
        fonts: FONTS,
        families: FAMILIES,
        on_key: Some(window::on_key),
        poll: Some(window::poll),
        ..AppSpec::without_init("Nesso", (1100.0, 720.0), window::view)
    });
    let handle = app.handle();
    settings::menu()
        .fold(app, App::menu_item)
        .init(move || Nesso::new(handle, settings))
        .titlebar(Titlebar::new(panel_header::HEIGHT))
        .standard_menus()
        .on_popup_menu(|nesso, request, _| nesso.popup = Some(PopupMenu::new(request)))
        .on_key_capture(window::on_key_capture)
        .on_placement(remembered::on_placement)
        .on_quit_request_with_reason(Nesso::quit)
        .on_quit(|nesso, _| scenes::clean_up(nesso))
}

fn main() -> ExitCode {
    // First, because the new version starts as a helper that puts itself in place of this one.
    #[cfg(target_os = "macos")]
    rune_update::macos::run_if_asked(|| None);
    #[cfg(windows)]
    updates::windows::dispatch();
    #[cfg(target_os = "linux")]
    if let Some(done) = updates::linux::dispatch() {
        return done;
    }
    if let Some(args) = cli::args() {
        return cli::run(args);
    }
    let args = Args::parse();
    if let Some(unknown) = rune::extra_args().first() {
        eprintln!("{}", unknown_option(unknown));
        return ExitCode::FAILURE;
    }
    // A scene brings its own document.
    let is_real = args.scene.is_none() && !args.headless();
    // It stands for those of the system.
    let languages = match env::var("NESSO_LANGUAGE") {
        Ok(language) => vec![language],
        Err(_) if is_real => language::system_languages(),
        // The same on every computer.
        Err(_) => Vec::new(),
    };
    let folder = data_folder();
    let (choices, unreadable) = match &folder {
        _ if !is_real => {
            let theme = env::var("NESSO_THEME").ok();
            let choices = Choices {
                theme,
                ..Choices::default()
            };
            (choices, None)
        }
        Ok(folder) => settings::read(folder),
        // The window says why.
        Err(_) => Default::default(),
    };
    let settings = Settings::new(choices, languages);
    settings.use_language();
    // Without one of the person's, it is Kernel.
    let theme = settings.use_theme();
    let refused = match unreadable {
        Some(error) => Some(explain(&error, About::Document)),
        None => theme.err(),
    };
    let mut app = app(settings);
    if !is_real {
        if refused.is_some() {
            eprintln!("NESSO_THEME must be the id of a theme, such as mist");
            return ExitCode::FAILURE;
        }
    } else {
        // Read here because the window needs its place before it exists, so nothing waits for it.
        let window = folder.as_deref().map(remembered::read).unwrap_or_default();
        if let Some(place) = remembered::place(&window) {
            app = app.window_placement(place);
        }
        let handle = app.handle();
        app = app.on_ready(move |_| {
            let (folder, window, refused) = (folder.clone(), window.clone(), refused.clone());
            handle.update(move |nesso, tx| {
                opening::start(nesso, tx);
                nesso.import.previous = previous_folder().ok();
                nesso.open(folder, &window);
                nesso.refused = refused;
                nesso.updates = Updates::start(nesso);
                let scheme = nesso.settings.color_scheme();
                nesso.handle.set_color_scheme(scheme);
            });
        });
    }
    #[cfg(all(windows, target_env = "msvc"))]
    rune::set_app_icon_resource(1);
    // As its entry in the menu says, so the system knows whose window this is.
    #[cfg(target_os = "linux")]
    rune::set_app_id("dev.nesso.next");
    app.run();
    ExitCode::SUCCESS
}
