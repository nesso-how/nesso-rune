//! A list driven by a text field: the arrows, Enter, and Esc act on the list while the cursor stays
//! in the field. Rune Kit's own combobox opens from a button instead.

use std::rc::Rc;

use rune::{Key, Tx};
use rune_kit::headless::{
    ComboboxFilter, ComboboxKeyOutcome, combobox_option_key, handle_combobox_search_key,
};
use rune_kit::{ComboboxEvent, ComboboxOption, ComboboxState, PopupItem, PopupList, TextInput};

/// How many rows Page Up and Page Down move by.
const PAGE: usize = 8;

/// Connects `input` to a list of `rows`. Without `suggest`, no row is highlighted until the person
/// moves to one, and Enter chooses the text as it is.
pub(crate) fn connect<S: 'static>(
    key: &str,
    state: &ComboboxState,
    access: fn(&mut S) -> &mut ComboboxState,
    rows: Vec<PopupItem>,
    suggest: bool,
    input: TextInput,
    on_choose: impl Fn(&mut S, &str, &mut Tx) + 'static,
) -> (TextInput, PopupList<S>) {
    let options: Rc<[ComboboxOption]> = rows
        .iter()
        .filter(|row| row.is_selectable())
        .map(|row| ComboboxOption::new(row.id(), row.label()))
        .collect();
    let every: Vec<usize> = (0..options.len()).collect();
    let active = state
        .active_index(&options, &every)
        .filter(|_| suggest || state.active().is_some())
        .map(|index| options[index].id.clone());
    let active_row = rows
        .iter()
        .position(|row| row.is_selectable() && Some(row.id()) == active.as_deref());
    let ids: Vec<String> = rows.iter().map(|row| row.id().to_owned()).collect();

    let on_choose = Rc::new(on_choose);
    let choose = on_choose.clone();
    let list_key = key.to_owned();
    let input = input
        .active_descendant(active.map(|id| combobox_option_key(key, &id)))
        .on_edit(move |s: &mut S| access(s).search_mut())
        .on_key_preview(move |s: &mut S, event, tx| {
            let state = access(s);
            if !state.is_open() {
                return false;
            }
            if event.key == Key::Enter && !suggest && state.active().is_none() {
                let text = state.search().text.trim().to_owned();
                state.close();
                choose(s, &text, tx);
                return true;
            }
            let filter = ComboboxFilter::External;
            match handle_combobox_search_key(state, &options, &filter, &list_key, PAGE, event, tx) {
                ComboboxKeyOutcome::Ignored => return false,
                ComboboxKeyOutcome::Handled => {}
                ComboboxKeyOutcome::Choose(id) => choose(s, &id, tx),
            }
            true
        });
    let list = PopupList::new(key, "")
        .items(rows)
        .active(active_row)
        .on_active(move |s: &mut S, row| {
            let id = ids[row].clone();
            access(s).step(ComboboxEvent::Highlight { id, reveal: false });
        })
        .on_choose(move |s: &mut S, id, tx| {
            access(s).close();
            on_choose(s, id, tx);
        });
    (input, list)
}
