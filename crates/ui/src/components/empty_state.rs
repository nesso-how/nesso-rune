use rune::{Align, El, col, text};

use crate::Theme;

/// Fills the space of what isn't there yet: why it is empty, and what to do about it.
pub fn empty_state(theme: &Theme, title: &str, detail: &str, action: Option<El>) -> El {
    let line = |content: &str| {
        let line = text(content.to_owned()).font(theme.ty.ui).wrap();
        line.max_w(480.0).align(Align::Center)
    };
    let title = line(title).color(theme.c.text_base);
    let detail = line(detail).color(theme.c.text_muted).mb(12.0);
    col()
        .w_full()
        .h_full()
        .center()
        .padding(24.0)
        .gap(4.0)
        .children([title, detail])
        .children(action)
}
