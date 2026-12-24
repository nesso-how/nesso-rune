//! The `nesso` program. Today it is only the window; the CLI and MCP come later.

mod center;
mod clipboard;
mod colors;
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

use nesso_host::storage::{data_folder, previous_folder};
use nesso_ui::components::panel_header;
use nesso_ui::{FAMILIES, FONTS};
use rune::{App, AppSpec, Titlebar, tooling::Args};
use window::Nesso;

fn app() -> App<Nesso> {
    let app = App::new(AppSpec {
        // Both panels at their first widths, and 200 points for the center.
        min_size: Some((780.0, 480.0)),
        scenes: scenes::SCENES,
        fonts: FONTS,
        families: FAMILIES,
        on_key: Some(window::on_key),
        poll: Some(window::poll),
        ..AppSpec::without_init("Nesso", (1100.0, 720.0), window::view)
    });
    let handle = app.handle();
    app.init(move || Nesso::new(handle))
        .titlebar(Titlebar::new(panel_header::HEIGHT))
        .standard_menus()
        .on_placement(remembered::on_placement)
        .on_quit_request_with_reason(Nesso::quit)
        .on_quit(|nesso, _| scenes::clean_up(nesso))
}

fn main() {
    let mut app = app();
    let args = Args::parse();
    // A scene brings its own document.
    if args.scene.is_none() && !args.headless() {
        let folder = data_folder();
        // Read here because the window needs its place before it exists, so nothing waits for it.
        let window = folder.as_deref().map(remembered::read).unwrap_or_default();
        if let Some(place) = remembered::place(&window) {
            app = app.window_placement(place);
        }
        let handle = app.handle();
        app = app.on_ready(move |_| {
            let (folder, window) = (folder.clone(), window.clone());
            handle.update(move |nesso, _| {
                nesso.import.previous = previous_folder().ok();
                nesso.open(folder, &window);
            });
        });
    }
    app.run();
}
