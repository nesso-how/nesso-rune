use rune::{El, Tx};
use rune_kit::Switch;

use crate::Theme;

/// Something that is on or off, and changes at once. `label` says what, for who can't see the text
/// beside it.
pub fn switch<S: 'static>(
    theme: &Theme,
    label: &str,
    is_on: bool,
    on_toggle: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let switch = Switch::new(is_on).label(label).hide_label().flat();
    switch.on_toggle_tx(on_toggle).build(theme)
}
