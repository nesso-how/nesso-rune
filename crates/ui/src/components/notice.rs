use rune::El;
use rune_kit::{Button, Callout};

use crate::Theme;

/// A strip across the window about something that went wrong. It stays until the app removes it.
pub fn notice(theme: &Theme, key: &str, title: &str, reason: &str, action: Button) -> El {
    Callout::danger()
        .banner()
        .title(title)
        .description(reason)
        .trailing(action.build(theme))
        .build(theme)
        .key(key)
}
