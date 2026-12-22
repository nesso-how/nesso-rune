use rune::PointerPress;
use rune_kit::Menu;

pub use rune_kit::{MenuEntry, MenuItem};

/// A menu open at a point, or closed without one. Finish it with `build_overlay`. `focus_return`
/// is the key of what gets the keyboard back when it closes.
pub fn context_menu(
    key: impl Into<String>,
    at: Option<PointerPress>,
    focus_return: impl Into<String>,
) -> Menu {
    let menu = Menu::new(key)
        .standard()
        .focus_return(focus_return)
        .open(at.is_some());
    match at {
        Some(point) => menu.at(point.x, point.y),
        None => menu,
    }
}
