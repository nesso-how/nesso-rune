use rune::{El, Live, PointerPress, Tx};
use rune_kit::Menu;

pub use rune_kit::{MenuEntry, MenuItem};

use super::icon_button::icon_button;
use crate::{Theme, icons};

/// The "…" button of a context menu. `open` gets where the menu goes: at the pointer, or under the
/// button if it is pressed from the keyboard.
pub fn menu_button<S: 'static>(
    theme: &Theme,
    label: &str,
    open: impl Fn(&mut S, PointerPress) + 'static,
) -> El {
    let drawn = Live::new([0.0; 4]);
    let button = drawn.clone();
    let press = move |state: &mut S, tx: &mut Tx| {
        let [x, y, _, height] = button.get();
        let under = PointerPress { x, y: y + height };
        open(state, tx.press_point().map_or(under, |at| at.window()));
    };
    let more = icon_button(&icons::ELLIPSIS, label).on_press(press);
    more.build(theme).drawn_rect_into(&drawn)
}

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
