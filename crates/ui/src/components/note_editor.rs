//! A Markdown text shown formatted. The field edits the source itself, so what is left alone can't
//! change: its syntax is only hidden on screen, and comes back where the cursor is.

use std::ops::Range;

use rune::{Color, El, InputPress, LineFill, LineLayout, Span, TextEdit, Tx};
use rune_markdown::{Event, Options, Parser, Tag, TagEnd};

pub use rune_kit::TextArea;

use super::text_field::field;
use crate::Theme;

/// A text longer than this, about fifty pages, stays plain: formatting it again at every letter
/// would slow down the writing.
const LONGEST: usize = 100_000;

/// A Markdown text of several lines under its label. It grows with the text, up to a height, then
/// scrolls. Return starts a new line, Tab leaves it, and ⌘-click opens a link. `S` is the app.
pub fn note_editor<S: 'static>(theme: &Theme, label: &str, edit: &TextEdit, input: TextArea) -> El {
    let look = Look::of(edit, theme);
    let links = look.links;
    let open = move |_: &mut S, press: &InputPress, tx: &mut Tx| {
        let at = press.glyph_offset().filter(|_| press.mods().primary());
        let link = at.and_then(|at| links.iter().find(|(label, _)| label.contains(&at)));
        // An address that can't be opened does nothing.
        link.is_some_and(|(_, address)| tx.open_url(address).is_ok())
    };
    let input = input
        .label(label)
        .width(None)
        .rows(4)
        .max_height(320.0)
        .scroll_bar(true)
        .return_inserts_newline(true)
        .indent_with_tab(false)
        .conceal(look.hidden)
        .replace_ranges(look.marks)
        .line_layouts(look.layouts)
        .line_fills(look.bars)
        .decorations(look.spans)
        .on_input_press(open);
    field(theme, label, strike(input.build(theme), &look.strikes))
}

/// `TextArea` can't strike a text through, but the field inside it can.
fn strike(mut el: El, ranges: &[Strike]) -> El {
    let children = std::mem::take(&mut el.children).into_iter();
    el.children = children.map(|child| strike(child, ranges)).collect();
    el.strikes(ranges.iter().copied())
}

type Strike = (usize, usize, Option<Color>);

/// How to draw a Markdown source, in byte ranges of it.
#[derive(Default)]
struct Look {
    spans: Vec<Span>,
    hidden: Vec<Range<usize>>,
    /// What is drawn in place of the start of a list item.
    marks: Vec<(Range<usize>, String)>,
    /// One for each line.
    layouts: Vec<LineLayout>,
    bars: Vec<LineFill>,
    strikes: Vec<Strike>,
    /// The text to click, and the address.
    links: Vec<(Range<usize>, String)>,
}

impl Look {
    fn of(edit: &TextEdit, theme: &Theme) -> Self {
        let source = edit.text.as_str();
        if source.len() > LONGEST {
            return Self::default();
        }
        let selection = edit.focused.then(|| edit.range());
        let touched = |range: &Range<usize>| {
            selection.is_some_and(|(from, to)| from <= range.end && to >= range.start)
        };
        let size = theme.ty.ui.size;
        let breaks = source.match_indices('\n').map(|(at, _)| at + 1);
        let lines: Vec<usize> = [0].into_iter().chain(breaks).collect();
        let line = |at: usize| lines.partition_point(|&start| start <= at) - 1;
        // Without the line break.
        let line_range = |line: usize| {
            let end = lines.get(line + 1).map_or(source.len(), |next| next - 1);
            lines[line]..end
        };

        let mut look = Self {
            layouts: vec![LineLayout::default(); lines.len()],
            ..Self::default()
        };
        let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_AUTOLINKS;
        let mut quotes = 0;
        // The open link: its address, and its label so far.
        let mut link: Option<(String, Option<Range<usize>>)> = None;
        for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
            if let Some((_, label)) = &mut link
                && !matches!(event, Event::End(TagEnd::Link))
            {
                let start = label.as_ref().map_or(range.start, |label| label.start);
                *label = Some(start..range.end);
            }
            let text = &source[range.clone()];
            let repeated = |c: char| text.len() - text.trim_start_matches(c).len();
            let inner = |n: usize| range.start + n..range.end - n;
            match event {
                Event::Start(Tag::Strong) => {
                    look.inline(source, &range, inner(2), touched(&range), Span::bold);
                }
                Event::Start(Tag::Emphasis) => {
                    look.inline(source, &range, inner(1), touched(&range), Span::italic);
                }
                Event::Start(Tag::Strikethrough) => {
                    let inner = inner(repeated('~'));
                    look.strikes.push((inner.start, inner.end, None));
                    look.inline(source, &range, inner, touched(&range), |span| span);
                }
                Event::Code(_) => {
                    let code = |span: Span| span.mono().size(size - 1.0).bg(theme.c.pressed, 2.0);
                    let inner = inner(repeated('`'));
                    look.inline(source, &range, inner, touched(&range), code);
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    link = Some((dest_url.into_owned(), None));
                }
                Event::End(TagEnd::Link) => {
                    if let Some((address, Some(label))) = link.take() {
                        let color = theme.c.text_accent;
                        let style = |span: Span| span.color(color).underline(color);
                        look.inline(source, &range, label.clone(), touched(&range), style);
                        look.links.push((label, address));
                    }
                }
                // Not a line underlined with dashes, which would turn into a heading while a list
                // is started under it.
                Event::Start(Tag::Heading { level, .. })
                    if text.starts_with('#')
                        && text.trim_start_matches('#').starts_with([' ', '\t']) =>
                {
                    let scale = [1.5, 1.3, 1.15, 1.0, 1.0, 1.0][level as usize - 1];
                    let span = Span::new(range.start, range.end).bold();
                    look.spans.push(span.size((size * scale).round()));
                    let rest = text.trim_start_matches('#').trim_start_matches([' ', '\t']);
                    if !touched(&line_range(line(range.start))) {
                        look.hidden.push(range.start..range.end - rest.len());
                    }
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    quotes += 1;
                    if quotes > 1 {
                        continue;
                    }
                    let end = range.start + text.trim_end().len();
                    let color = theme.c.text_muted;
                    look.spans.push(Span::new(range.start, end).color(color));
                    look.bars
                        .push(LineFill::new(range.start, end).left_bar(2.0, theme.c.border_base));
                    for line in line(range.start)..=line(end) {
                        look.layouts[line].first_line_x += 12.0;
                        look.layouts[line].wrap_x += 12.0;
                        let whole = line_range(line);
                        let start = whole.start.max(range.start);
                        let rest = unquoted(&source[start..whole.end]);
                        if !touched(&whole) {
                            look.hidden.push(start..whole.end - rest.len());
                        }
                    }
                }
                Event::End(TagEnd::BlockQuote(_)) => quotes -= 1,
                Event::Start(Tag::Item) => {
                    let line = line(range.start);
                    let whole = line_range(line);
                    let shown = touched(&whole);
                    let text = &source[range.start..whole.end];
                    let number = text.trim_start_matches(|c: char| c.is_ascii_digit());
                    let bullet = number.len() == text.len();
                    let rest = number.get(1..).unwrap_or_default().trim_start_matches(' ');
                    let marker = &text[..text.len() - rest.len()];
                    let task = ["[ ] ", "[x] ", "[X] "]
                        .iter()
                        .position(|t| rest.starts_with(t));
                    let (marker_drawn, task_drawn) = match task {
                        _ if shown => (marker.into(), task.map_or("", |_| &rest[..4])),
                        None if bullet => (format!("•{}", &marker[1..]), ""),
                        None => (marker.into(), ""),
                        Some(task) => {
                            let marker = if bullet { "" } else { marker };
                            (marker.into(), if task == 0 { "☐ " } else { "☑ " })
                        }
                    };
                    let before = &source[whole.start..range.start];
                    let before = if shown { before } else { unquoted(before) };
                    let drawn = width(before) + width(&marker_drawn) + width(task_drawn);
                    look.layouts[line].wrap_x += drawn * size;
                    if !shown {
                        let at = whole.end - rest.len();
                        look.marks.push((range.start..at, marker_drawn));
                        if task.is_some() {
                            look.marks.push((at..at + 4, task_drawn.into()));
                        }
                    }
                }
                _ => {}
            }
        }
        look
    }

    /// Styles `inner`, and hides what is around it in `outer` unless `shown`.
    fn inline(
        &mut self,
        source: &str,
        outer: &Range<usize>,
        inner: Range<usize>,
        shown: bool,
        style: impl Fn(Span) -> Span,
    ) {
        self.spans.push(style(Span::new(inner.start, inner.end)));
        let around = [outer.start..inner.start, inner.end..outer.end];
        let around = around.into_iter().filter(|range| !range.is_empty());
        // A line break stays.
        let around = around.filter(|range| !shown && !source[range.clone()].contains('\n'));
        self.hidden.extend(around);
    }
}

/// A line of a quote without its markers.
fn unquoted(mut line: &str) -> &str {
    while let Some(rest) = line.trim_start_matches(' ').strip_prefix('>') {
        line = rest.strip_prefix(' ').unwrap_or(rest);
    }
    line
}

/// How wide the start of a list item is in Geist, for a font size of 1. Rune can't tell before it
/// draws, and the lines after the first start there.
fn width(marker: &str) -> f32 {
    const DIGITS: [f32; 10] = [
        0.663, 0.384, 0.619, 0.613, 0.615, 0.626, 0.593, 0.524, 0.604, 0.593,
    ];
    let widths = marker.chars().map(|c| match c {
        '0'..='9' => DIGITS[c as usize - '0' as usize],
        '-' => 0.419,
        '*' => 0.43,
        '+' => 0.558,
        '•' => 0.312,
        '.' => 0.201,
        ')' => 0.274,
        '>' => 0.544,
        '[' | ']' => 0.347,
        'x' | 'X' => 0.6,
        '☐' | '☑' => 0.84,
        _ => 0.25,
    });
    widths.sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is on screen; with `^` in the source, where the cursor is.
    fn shown(source: &str) -> String {
        let cursor = source.find('^');
        let mut edit = TextEdit::new(source.replacen('^', "", 1));
        if let Some(at) = cursor {
            edit.focused = true;
            edit.set_selection(at, at);
        }
        let look = Look::of(&edit, crate::theme(false));
        edit.set_concealed(look.hidden);
        edit.set_replacements(look.marks);
        edit.display().0.to_string()
    }

    #[test]
    fn syntax_is_hidden_away_from_the_cursor() {
        let cases = [
            (
                "A **b *c*** `d` ~~é~~ ~f~, [g *h*](https://nesso.how)",
                "A b c d é f, g h",
            ),
            ("a **b**^, *c*", "a **b**, c"),
            ("a **b**, ^*c*", "a b, *c*"),
            (
                "https://nesso.how <https://nesso.how>",
                "https://nesso.how https://nesso.how",
            ),
            ("# One\n### *Two*\n#three", "One\nTwo\n#three"),
            ("# One\n## Two^", "One\n## Two"),
            ("> one\n> - two\n>> three", "one\n• two\nthree"),
            ("> one\n> tw^o", "one\n> two"),
            (
                "- one\n  * two\n1. three\n   + four",
                "• one\n  • two\n1. three\n   • four",
            ),
            ("- one\n- tw^o\n  - three", "• one\n- two\n  • three"),
            (
                "- [ ] one\n- [x] two\n1. [ ] three",
                "☐ one\n☑ two\n1. ☐ three",
            ),
            ("- [ ] one^", "- [ ] one"),
        ];
        for (source, expected) in cases {
            assert_eq!(shown(source), expected, "{source}");
        }
    }

    #[test]
    fn the_rest_stays_as_it_is_written() {
        let sources = [
            "",
            "1.",
            "[",
            "[]()",
            "****",
            "2 * 3 * 4 **open",
            "```\n**a**\n# b\n```",
            "a\n-",
            "a\n---",
            "#a\n-",
            "![a](b.png)",
            "| a | b |\n|---|---|\n| 1 | 2 |",
        ];
        for source in sources {
            assert_eq!(shown(source), source);
        }
        let long = "**a** ".repeat(LONGEST / 5);
        assert_eq!(shown(&long), long);
    }

    #[test]
    fn a_wrapped_line_starts_under_its_text() {
        let wraps = |source| {
            let look = Look::of(&TextEdit::new(source), crate::theme(false));
            look.layouts
                .iter()
                .map(|l| l.wrap_x.round())
                .collect::<Vec<_>>()
        };
        assert_eq!(wraps("a\n- b\n  - c\n\n10. d"), [0.0, 7.0, 14.0, 0.0, 19.0]);
        assert_eq!(wraps("> a\n> - b"), [12.0, 19.0]);
    }
}
