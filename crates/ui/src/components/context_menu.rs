use rune::labels::label;
use rune::{Cx, El, Key, Label, Live, PointerPress, PopupEntry, PopupMenuRequest, Tx};
use rune_kit::{Menu, State};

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

fn row_key(id: &str) -> String {
    format!("popup-menu-{id}")
}

/// The menu of a text field, or of a text to copy, where the system has none to show, as on Linux.
/// The focus stays in the field, as with one of the system: losing it would save or close the
/// field. So the menu gets its keys from `press_key`, before the field.
pub struct PopupMenu {
    request: PopupMenuRequest,
    /// The highlighted item, among those that can be picked.
    at: Option<usize>,
    /// A key highlighted it, and the pointer hasn't moved since: the rows that scroll under a still
    /// pointer don't take the highlight.
    by_key: bool,
}

impl PopupMenu {
    pub fn new(request: PopupMenuRequest) -> Self {
        Self {
            request,
            at: None,
            by_key: false,
        }
    }

    /// Rune also closes it, for example when the person goes to another window.
    pub fn is_open(&self) -> bool {
        self.request.is_open()
    }

    fn ids(&self) -> Vec<&str> {
        let entries = self.request.menu().entries().iter();
        let ids = entries.filter_map(|entry| match entry {
            PopupEntry::Item(item) if item.is_enabled() => Some(item.id()),
            _ => None,
        });
        ids.collect()
    }

    /// Call it for every key while it is open: none is for what lies below.
    pub fn press_key(&mut self, key: &Key, tx: &mut Tx) {
        let ids = self.ids();
        let count = ids.len();
        match key {
            Key::Escape => tx.resolve_popup_menu(None),
            // Not one held since before the menu opened.
            Key::Enter if !tx.key_repeat() => {
                if let Some(at) = self.at {
                    tx.resolve_popup_menu(Some(ids[at]));
                }
            }
            Key::Down | Key::Up if count > 0 => {
                let at = match (self.at, key) {
                    (None, Key::Down) => 0,
                    (None, _) => count - 1,
                    (Some(at), Key::Down) => (at + 1) % count,
                    (Some(at), _) => (at + count - 1) % count,
                };
                // In a short window the menu scrolls.
                tx.scroll_into_view(row_key(ids[at]));
                self.at = Some(at);
                self.by_key = true;
            }
            _ => {}
        }
    }

    /// `popup` finds it in the state.
    pub fn build<S: 'static>(
        &self,
        cx: &mut Cx<S>,
        theme: &Theme,
        overlays: &mut Vec<El>,
        popup: fn(&mut S) -> Option<&mut Self>,
    ) {
        if !self.is_open() {
            return;
        }
        // A press on an item would take the focus too.
        cx.keyboard_focus_only();
        let ids = self.ids();
        let point = self.request.point();
        let mut menu = Menu::new("popup-menu")
            .standard()
            .modal(false)
            .label(label(Label::ContextMenu))
            .open(true)
            .at(point.x, point.y)
            .on_close_tx(|_: &mut S, tx| tx.resolve_popup_menu(None));
        for entry in self.request.menu().entries() {
            // No field of ours adds a submenu.
            let PopupEntry::Item(item) = entry else {
                menu = menu.separator();
                continue;
            };
            let id = item.id().to_owned();
            let at = ids.iter().position(|id| id == &item.id());
            let mut row = MenuItem::new(item.title())
                .key(row_key(&id))
                .disabled(!item.is_enabled())
                .on_hover(move |state: &mut S, over, _| {
                    if let Some(popup) =
                        popup(state).filter(|popup| !popup.by_key && (over || popup.at == at))
                    {
                        popup.at = at.filter(|_| over);
                    }
                })
                .on_select_tx(move |_: &mut S, tx| tx.resolve_popup_menu(Some(&id)));
            if at.is_some() && at == self.at {
                row = row.state(State::Hover);
            }
            if let Some(shortcut) = item.key_equivalent_shortcut() {
                row = row.shortcut(shortcut.menu_keycaps().join("+"));
            }
            menu = menu.item(row);
        }
        let mut layer = Vec::new();
        menu.build_overlay(theme, &mut layer);
        // Also over a dialog, whose fields have this menu too.
        overlays.extend(layer.into_iter().map(|el| {
            el.preserve_focus_on_press(true)
                .modal_exempt(true)
                .on_pointer_move_local(move |state: &mut S, _, tx| {
                    if let Some(popup) = popup(state) {
                        popup.by_key = false;
                    }
                    tx.live_only();
                })
        }));
    }
}
