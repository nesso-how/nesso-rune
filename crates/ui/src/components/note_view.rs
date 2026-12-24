//! A Markdown text to read, with the look it has in the [editor](super::note_editor).

use rune::{El, TextStyle, Tx};
use rune_kit::{Markdown, MarkdownStyle, MissingImage};

use crate::Theme;

pub fn note_view<S: 'static>(theme: &Theme, text: &str) -> El {
    let body = TextStyle {
        line_height: 20.0,
        ..theme.ty.ui
    };
    let style = MarkdownStyle::from_kit(theme).body_font(body);
    // An address that can't be opened does nothing.
    let open = |_: &mut S, address: &str, tx: &mut Tx| drop(tx.open_url(address));
    // The editor keeps lines and tags as they are written, and shows no images.
    let markdown = Markdown::new(text).hard_breaks(true).html_as_text(true);
    let markdown = markdown.missing_image(MissingImage::AltText);
    markdown.on_link_tx(open).render(&style)
}
