use rune::{Align, Cursor, El, Key, Side, Tx, el, icon, memo};
use rune_kit::search::Fold;
use rune_kit::{ComboboxEvent, PopupItem, TextInput};

pub use rune_kit::ComboboxState;

use super::text_field::{characters_left_beside, text_field};
use crate::{Theme, icons, options};

/// A name to choose from a list, or a new one to create.
pub struct Choice<'a> {
    pub key: &'a str,
    pub label: &'a str,
    /// Empty when nothing is chosen.
    pub value: &'a str,
    pub names: &'a [String],
    /// Others, listed last: Enter takes one only if it was moved to or typed whole.
    pub suggested: &'a [&'static str],
    /// The row that creates the name it is given.
    pub create: fn(&str) -> String,
    pub clear: &'a str,
    /// The most characters a new name can have.
    pub limit: usize,
}

/// A text field that lists the names matching what is typed. `on_choose` gets the name, which is
/// new when it isn't in the list, or an empty one to clear the choice. Leaving the field or
/// pressing Esc brings the current value back.
///
/// Ours, because Rune Kit's combobox opens from a button and has a field of its own.
pub fn choice<S: 'static>(
    theme: &Theme,
    state: &ComboboxState,
    access: fn(&mut S) -> &mut ComboboxState,
    choice: Choice,
    on_choose: impl Fn(&mut S, &str, &mut Tx) + 'static,
    overlays: &mut Vec<El>,
) -> El {
    let Choice {
        key,
        label,
        value,
        names,
        suggested,
        create,
        clear,
        limit,
    } = choice;
    let mut shown = state.search().clone();
    if !shown.focused {
        shown.replace_text(value);
    }
    let typed = shown.text.trim().to_owned();
    // Before anything is typed, the list has every other name.
    let query = if typed == value { "" } else { &typed };
    let fold = Fold::default();
    // Unlike the search, accents matter here: "e" and "è" are different names.
    let same = |name: &str| !query.is_empty() && name.to_lowercase() == query.to_lowercase();
    let matches = |name: &&str| same(name) || *name != value && fold.contains(name, query);
    let row = |name| PopupItem::new(name, name);
    let names = names.iter().map(String::as_str);
    let suggested = suggested.iter().copied();
    let is_known = names.clone().chain(suggested.clone()).any(same);
    let mut rows: Vec<_> = names.filter(matches).map(row).collect();
    if !query.is_empty() && !is_known {
        let plus = icon(&icons::PLUS, 14.0).color(theme.c.icon_muted);
        rows.push(PopupItem::new(&typed, create(&typed)).leading(plus));
    }
    rows.extend(suggested.filter(matches).map(row));
    if is_known {
        // First, because Enter takes the first.
        rows.sort_by_key(|row| !same(row.id()));
    }

    let open = |state: &mut ComboboxState| {
        // Opening clears the text.
        let text = state.search().clone();
        state.step(ComboboxEvent::Toggle { current: None });
        *state.search_mut() = text;
    };
    let settle = |state: &mut ComboboxState, value: &str| {
        state.close();
        let field = state.search_mut();
        field.replace_text(value);
        field.set_selection(0, value.len());
        field.focused = true;
    };

    let start = value.to_owned();
    let on_choose = std::rc::Rc::new(on_choose);
    let on_clear = on_choose.clone();
    let mut input = TextInput::new(&shown)
        .max_len(limit)
        .on_focus_change(move |s: &mut S, focused, _: &mut Tx| {
            let state = access(s);
            if !focused {
                state.close();
            } else if !state.is_open() {
                settle(state, &start);
                open(state);
            }
        })
        .on_change(move |s: &mut S, _: &mut Tx| {
            let state = access(s);
            if !state.is_open() {
                open(state);
            }
            state.step(ComboboxEvent::Edited);
        })
        .on_key(move |s: &mut S, event, _: &mut Tx| {
            let state = access(s);
            let opens = event.key == Key::Down && !state.is_open();
            if opens {
                open(state);
            }
            opens
        });
    if !shown.text.is_empty() {
        input = input
            .clear_button()
            .clear_button_label(clear)
            .on_action(move |s: &mut S, tx| {
                settle(access(s), "");
                on_clear(s, "", tx);
            });
    }
    let open_list = state.is_open() && !rows.is_empty();
    let current = value.to_owned();
    let (input, list) = options::connect(
        key,
        state,
        access,
        rows,
        !query.is_empty(),
        input,
        move |s: &mut S, name, tx| {
            settle(access(s), name);
            if name != current {
                on_choose(s, name, tx);
            }
        },
    );
    let width = memo::layout(key).map_or(260.0, |[_, _, width, _]| width);
    list.anchored(key, Side::Bottom, Align::Start, 4.0)
        .open(open_list)
        .width(width)
        .label(label)
        .build(theme, overlays);
    // A click in a text field puts the cursor where it lands, and typing would add to the current
    // name. This one, up to the clear button, selects the name as Tab does.
    let press = (!shown.focused && !shown.text.is_empty()).then(|| {
        let field = key.to_owned();
        el().pin(Some(0.0), None, Some(32.0), Some(0.0))
            .h(36.0)
            .cursor(Cursor::Text)
            .a11y_hidden()
            .on_press(move |_: &mut S, tx: &mut Tx| tx.focus(&field, false))
    });
    let left = characters_left_beside(theme, &shown, limit);
    let field = text_field(theme, label, input).key(key);
    field.children(press).children(left)
}
