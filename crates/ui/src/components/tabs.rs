use rune::{Color, El, Tx};
use rune_kit::{SegmentedControl, SegmentedLook};

use crate::Theme;

/// Different ways to show the same thing, one at a time. `label` says what they choose.
pub fn tabs<S: 'static>(
    theme: &Theme,
    label: &str,
    names: &[String],
    shown: usize,
    on_choose: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
) -> El {
    let look = SegmentedLook {
        track_fill: Color::TRANSPARENT,
        indicator_fill: theme.c.pressed,
        ..SegmentedLook::flat(theme)
    };
    SegmentedControl::new(names, Some(shown))
        .as_tabs()
        .fit()
        .scrolls(false)
        .look(look)
        .label(label)
        .on_pick(on_choose)
        .build(theme)
}
