//! The `nesso` program. Today it is only the window; the CLI and MCP come later.

mod concepts;
mod connections;
mod details;
mod explorer;
mod messages;
mod scenes;
mod search;
mod window;

use nesso_ui::components::panel_header;
use nesso_ui::{FAMILIES, FONTS};
use rune::{App, AppSpec, Titlebar};
use window::Nesso;

fn app() -> App<Nesso> {
    let app = App::new(AppSpec {
        scenes: scenes::SCENES,
        fonts: FONTS,
        families: FAMILIES,
        on_key: Some(window::on_key),
        ..AppSpec::without_init("Nesso", (1100.0, 720.0), window::view)
    });
    let handle = app.handle();
    app.init(move || Nesso::new(handle))
        .titlebar(Titlebar::new(panel_header::HEIGHT))
        .standard_menus()
        .on_quit_request_with_reason(Nesso::quit)
}

fn main() {
    let app = app();
    let handle = app.handle();
    // Only now, because a scene brings its own document.
    app.on_ready(move |_| handle.update(|nesso, _| nesso.open(nesso_host::storage::data_folder())))
        .run();
}
