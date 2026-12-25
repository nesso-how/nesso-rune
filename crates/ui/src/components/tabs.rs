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
    let tabs = segments(theme, label, names, shown).as_tabs();
    tabs.on_pick(on_choose).build(theme)
}

/// A setting with few values, all in sight. `label` says what it is.
pub fn options<S: 'static>(
    theme: &Theme,
    label: &str,
    names: &[String],
    chosen: usize,
    on_choose: impl Fn(&mut S, usize, &mut Tx) + Clone + 'static,
) -> El {
    let options = segments(theme, label, names, chosen);
    options.on_pick(on_choose).build(theme)
}

fn segments(theme: &Theme, label: &str, names: &[String], chosen: usize) -> SegmentedControl {
    let look = SegmentedLook {
        track_fill: Color::TRANSPARENT,
        indicator_fill: theme.c.pressed,
        ..SegmentedLook::flat(theme)
    };
    SegmentedControl::new(names, Some(chosen))
        .fit()
        .scrolls(false)
        .look(look)
        .label(label)
}
