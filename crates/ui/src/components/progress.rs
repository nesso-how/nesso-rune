use rune::El;
use rune_kit::Progress;

use crate::Theme;

/// How much of something is done, from 0 to 1. `label` says of what, and is above the bar.
pub fn progress(theme: &Theme, label: &str, value: f32) -> El {
    Progress::new(Some(value))
        .label(label)
        .height(4.0)
        .build(theme)
}
