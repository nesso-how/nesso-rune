//! The `nesso` program: the window or, with a command, the CLI. MCP comes later.

mod agents;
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
mod graph;
mod import;
mod layout;
mod messages;
mod plugins;
mod remembered;
mod scenes;
mod search;
mod window;
mod zoom;

use messages::{About, explain};
use nesso_host::{
    chosen_theme,
    cli::unknown_option,
    storage::{data_folder, previous_folder},
};
use nesso_ui::components::panel_header;
use nesso_ui::{FAMILIES, FONTS, language};
use rune::{App, AppSpec, Titlebar, tooling::Args};
use std::{env, process::ExitCode};
use window::Nesso;

fn app() -> App<Nesso> {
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
    zoom::menu(app)
        .init(move || Nesso::new(handle))
        .titlebar(Titlebar::new(panel_header::HEIGHT))
        .standard_menus()
        .on_placement(remembered::on_placement)
        .on_quit_request_with_reason(Nesso::quit)
        .on_quit(|nesso, _| scenes::clean_up(nesso))
}

fn main() -> ExitCode {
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
    match env::var("NESSO_LANGUAGE") {
        Ok(chosen) => language::choose(&[chosen]),
        Err(_) if is_real => language::choose(&language::system_languages()),
        // The same on every computer.
        Err(_) => {}
    }
    let folder = data_folder();
    let chosen = match &folder {
        _ if !is_real => Ok(env::var("NESSO_THEME").ok()),
        Ok(folder) => chosen_theme(folder).map_err(|error| explain(&error, About::Document)),
        // The window says why.
        Err(_) => Ok(None),
    };
    // The one that is there without a choice is Kernel.
    let theme = chosen.and_then(|id| id.map_or(Ok(()), |id| plugins::use_theme(&id)));
    let mut app = app();
    if !is_real {
        if theme.is_err() {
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
            let (folder, window, theme) = (folder.clone(), window.clone(), theme.clone());
            handle.update(move |nesso, _| {
                nesso.import.previous = previous_folder().ok();
                nesso.open(folder, &window);
                nesso.refused = theme.err();
            });
        });
    }
    app.run();
    ExitCode::SUCCESS
}
