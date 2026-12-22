//! A concept's note. The field edits the Markdown source itself, so what the user leaves alone
//! can't change; as in Nesso, its syntax is only hidden on screen, away from the caret.

use rune::{Color, KeyEvent, Span, TextEdit};
use rune_markdown::{Event, LinkType, Parser, Tag, TagEnd};
use std::ops::Range;

pub struct Note {
    pub concept: usize,
    pub edit: TextEdit,
}

/// How to draw a Markdown source, in byte ranges of it.
#[derive(Default)]
pub struct Look {
    pub spans: Vec<Span>,
    pub hidden: Vec<Range<usize>>,
    pub bullets: Vec<(Range<usize>, &'static str)>,
}

impl Look {
    /// Styles `inner` and hides the rest of `outer`, unless the caret is there.
    fn inline(&mut self, source: &str, outer: Range<usize>, span: Span, shown: bool) {
        let (start, end) = (span.start as usize, span.end as usize);
        self.spans.push(span);
        if !shown {
            self.hidden.extend(
                [outer.start..start, end..outer.end]
                    .into_iter()
                    .filter(|range| !range.is_empty() && !source[range.clone()].contains('\n')),
            );
        }
    }
}

/// `selection` is the field's while it has focus.
pub fn look(
    source: &str,
    selection: Option<(usize, usize)>,
    link_color: Color,
    code: Color,
) -> Look {
    let mut look = Look::default();
    let touched = |range: &Range<usize>| {
        selection.is_some_and(|(from, to)| from <= range.end && to >= range.start)
    };
    let mut ordered = Vec::new();
    // The open link's label end so far.
    let mut link: Option<usize> = None;
    for (event, range) in Parser::new(source).into_offset_iter() {
        let shown = touched(&range);
        let inner = |n: usize| Span::new(range.start + n, range.end - n);
        if let (Event::End(TagEnd::Link), Some(end)) = (&event, link) {
            link = None;
            if end > range.start + 1 {
                let span = Span::new(range.start + 1, end).color(link_color);
                look.inline(source, range, span, shown);
            }
            continue;
        }
        match event {
            Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                ..
            }) => {
                link = Some(range.start);
                continue;
            }
            Event::Start(Tag::Strong) => {
                look.inline(source, range.clone(), inner(2).bold(), shown);
            }
            Event::Start(Tag::Emphasis) => {
                look.inline(source, range.clone(), inner(1).italic(), shown);
            }
            Event::Code(_) => {
                let text = &source[range.clone()];
                let ticks = text.len() - text.trim_start_matches('`').len();
                let span = inner(ticks).mono().bg(code, 2.0);
                look.inline(source, range.clone(), span, shown);
            }
            Event::Start(Tag::List(start)) => ordered.push(start.is_some()),
            Event::End(TagEnd::List(_)) => {
                ordered.pop();
            }
            Event::Start(Tag::Item) if ordered.last() == Some(&false) => {
                let item = source[range.clone()].trim_end();
                if !touched(&(range.start..range.start + item.len())) {
                    look.bullets.push((range.start..range.start + 1, "•"));
                }
            }
            _ => {}
        }
        if let Some(end) = &mut link {
            *end = range.end.max(*end);
        }
    }
    look
}

/// ⌘B and ⌘I. Returns whether the key was one of them.
pub fn shortcut(edit: &mut TextEdit, key: &KeyEvent) -> bool {
    let marker = match () {
        _ if key.is_command('b') => "**",
        _ if key.is_command('i') => "*",
        _ => return false,
    };
    toggle(edit, marker);
    true
}

/// Wraps the selection in `marker`, or unwraps it.
fn toggle(edit: &mut TextEdit, marker: &str) {
    let (from, to) = edit.range();
    let stars = |text: &str, rest: &str| text.len() - rest.len();
    let before = &edit.text[..from];
    let after = &edit.text[to..];
    let around = stars(before, before.trim_end_matches('*'))
        .min(stars(after, after.trim_start_matches('*')));
    // `***` is both, `**` only bold.
    let wrapped = if marker.len() == 2 {
        around >= 2
    } else {
        around % 2 == 1
    };
    let text = edit.selected().to_owned();
    let n = marker.len();
    edit.undo_group(|edit| {
        if wrapped {
            edit.set_selection(from - n, to + n);
            edit.insert(&text);
            edit.set_selection(from - n, to - n);
        } else {
            edit.insert(&format!("{marker}{text}{marker}"));
            edit.set_selection(from + n, to + n);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(source: &str, selection: Option<(usize, usize)>) -> String {
        let look = look(source, selection, Color::default(), Color::default());
        let mut edit = TextEdit::new(source);
        edit.set_concealed(look.hidden);
        edit.set_replacements(look.bullets);
        assert_eq!(edit.text, source);
        edit.display().0.to_string()
    }

    #[test]
    fn hides_syntax_away_from_the_caret() {
        let source =
            "The **pull** of *é* and `x`, [a *b*](https://nesso.how)\n\n- one\n- two\n\n1. n";
        assert_eq!(
            shown(source, None),
            "The pull of é and x, a b\n\n• one\n• two\n\n1. n"
        );
        assert_eq!(
            shown(source, Some((7, 7))),
            "The **pull** of é and x, a b\n\n• one\n• two\n\n1. n"
        );
        let literal = "```\n**a**\n```\n2 * 3 * 4 **open";
        assert_eq!(shown(literal, None), literal);
    }

    #[test]
    fn toggles_bold_and_italic() {
        let mut edit = TextEdit::new("an idea");
        edit.set_selection(3, 7);
        toggle(&mut edit, "**");
        assert_eq!(edit.text, "an **idea**");
        toggle(&mut edit, "*");
        assert_eq!(edit.text, "an ***idea***");
        toggle(&mut edit, "**");
        assert_eq!(edit.text, "an *idea*");
        toggle(&mut edit, "*");
        assert_eq!((edit.text.as_str(), edit.selected()), ("an idea", "idea"));
        edit.undo();
        assert_eq!(edit.text, "an *idea*");
    }
}
