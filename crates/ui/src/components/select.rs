use rune_kit::{Select, SelectAppearance, SelectOption};

pub use rune_kit::SelectState;

/// One of a few things, each an id and a name, in a list that opens. Finish it with `on_choose`
/// and `build`.
pub fn select<S: 'static>(
    key: &str,
    label: &str,
    options: &[(&str, String)],
    chosen: &str,
    state: &SelectState,
    access: impl for<'a> Fn(&'a mut S) -> &'a mut SelectState + 'static,
) -> Select {
    let options = options
        .iter()
        .map(|(id, name)| SelectOption::new(*id, name.clone()));
    Select::options(key, options)
        .appearance(SelectAppearance::Field)
        .width(160.0)
        .label(label)
        .current(Some(chosen))
        .open_state(state, access)
}
