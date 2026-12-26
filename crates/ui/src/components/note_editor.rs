//! A Markdown text shown formatted. The field edits the source itself, so what is left alone can't
//! change: its syntax is only hidden on screen, and comes back where the cursor is.

use std::{cell::RefCell, ops::Range};

use rune::{
    ClipboardContent, Color, El, FieldMenuContext, InputPress, Key, KeyEvent, LineFill, LineLayout,
    Mods, PopupItem, PopupMenu, Shortcut, Span, TextEdit, TextHighlight, Tx, col, row, text,
};
use rune_markdown::{Event, Tag, TagEnd};

pub use rune_kit::TextArea;

mod review;
mod writing;

use super::{icon_button::icon_button, text_field::field};
use crate::{Theme, icons, t, theme::note_review_colors};
pub use review::OriginalTexts;
use review::Review;
use writing::{Format, Marker, events, inner, line_at, lines_of};

/// A text longer than this, about fifty pages, stays plain: formatting it again at every letter
/// would slow down the writing.
const LONGEST: usize = 100_000;

/// After this many seconds without a key, what is written next is undone apart.
const PAUSE: f64 = 1.0;

/// A note in the state of the app.
#[derive(Default)]
pub struct Note {
    pub edit: TextEdit,
    /// When the last key was pressed.
    key_at: f64,
    review: RefCell<Option<Review>>,
    next: usize,
}

impl Note {
    pub fn set_originals(&mut self, originals: Option<OriginalTexts>) {
        let review = self.review.get_mut();
        if review.as_ref().map(|it| &it.originals) != originals.as_ref() {
            *review = originals.map(Review::new);
            self.next = 0;
        }
    }
}

/// A Markdown text of several lines under its label. It grows with the text, up to a height, then
/// scrolls. Return and Tab work on the items of a list; elsewhere Tab leaves the field. ⌘-click
/// opens a link. `note` finds in the app what `edit` shows, and `changed` runs after each change.
pub fn note_editor<S: 'static>(
    theme: &Theme,
    label: &str,
    model: &Note,
    input: TextArea,
    note: fn(&mut S) -> &mut Note,
    changed: fn(&mut S),
    checked: fn(&mut S, &mut Tx),
) -> El {
    let edit = &model.edit;
    let mut look = Look::of(edit, theme);
    let [yellow, green, word] = note_review_colors(theme);
    let mut review = model.review.borrow_mut();
    let mut jumps = Vec::new();
    if let Some(review) = review.as_mut() {
        review.show(&edit.text);
        look.bars.extend(
            review
                .lines
                .iter()
                .map(|it| LineFill::new(it.start, it.end).bg(green).radius(0.0)),
        );
        look.spans.extend(
            review
                .words
                .iter()
                .map(|it| Span::new(it.start, it.end).bg(word, 2.0)),
        );
        jumps.extend(review.places.iter().enumerate().map(|(i, &at)| {
            TextHighlight::caret(at, Color::TRANSPARENT).key(format!("note-change-{i}"))
        }));
    }
    let (links, tasks) = (look.links, look.tasks);
    let write = move |state: &mut S, act: &dyn Fn(&mut Note) -> bool| {
        let done = act(note(state));
        if done {
            changed(state);
        }
        done
    };
    let press = move |state: &mut S, press: &InputPress, tx: &mut Tx| {
        let Some(at) = press.glyph_offset() else {
            return false;
        };
        if press.mods().primary() {
            let link = links.iter().find(|(label, _)| label.contains(&at));
            // An address that can't be opened does nothing.
            return link.is_some_and(|(_, address)| tx.open_url(address).is_ok());
        }
        let task = tasks.iter().find(|&&task| (task..task + 3).contains(&at));
        task.is_some_and(|&task| write(state, &|note| writing::toggle_task(&mut note.edit, task)))
    };
    let key = move |state: &mut S, key: &KeyEvent, tx: &mut Tx| {
        write(state, &|Note { edit, key_at, .. }| {
            if tx.clock() - *key_at > PAUSE {
                edit.break_history_group();
            }
            *key_at = tx.clock();
            press_key(edit, key, tx)
        })
    };
    let paste = move |state: &mut S, pasted: &ClipboardContent, _: &mut Tx| {
        write(state, &|note| {
            writing::paste_link(&mut note.edit, pasted.text())
        })
    };
    let menu = |_: &mut S, _: &FieldMenuContext, menu: PopupMenu| {
        let item = |(format, key): (Format, _)| {
            PopupItem::new(format.name(), format.name()).key_equivalent(shortcut(key))
        };
        menu.separator().items(Format::ALL.map(item))
    };
    let pick = move |state: &mut S, id: &str, _: &FieldMenuContext, _: &mut Tx| {
        let format = Format::ALL.iter().find(|(format, _)| format.name() == id);
        write(state, &|note| {
            format.is_some_and(|(format, ..)| format.toggle(&mut note.edit))
        });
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
        .on_edit(move |state: &mut S| &mut note(state).edit)
        .on_change(move |state: &mut S, _| changed(state))
        .on_input_press(press)
        .on_key(key)
        .on_input_paste(paste)
        .field_menu(menu, pick);
    let input = match review.as_ref() {
        None => strike(input.build(theme), &look.strikes, &[]),
        Some(review) => {
            let count = jumps.len();
            let next = icon_button(&icons::ARROW_DOWN, t!("note.next"))
                .aria_disabled(count == 0)
                .press_on_return(true)
                .on_press(move |state: &mut S, tx: &mut Tx| {
                    let next = &mut note(state).next;
                    let place = *next % count;
                    *next = place + 1;
                    tx.scroll_center_highlight_in(
                        "note-review",
                        "scroll/input",
                        format!("note-change-{place}"),
                    );
                })
                .build(theme)
                .key("note-next");
            let done = icon_button(&icons::CHECK, t!("note.done"))
                .press_on_return(true)
                .on_press(checked)
                .build(theme)
                .key("note-done");
            let words = if review.originals.several {
                t!("note.written-on-several")
            } else {
                t!("note.written-on-two")
            };
            let words = text(words)
                .font(theme.ty.ui)
                .color(theme.c.text_base)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap_anywhere();
            let strip = row()
                .w_full()
                .center_y()
                .gap(4.0)
                .px(8.0)
                .py(4.0)
                .fill(yellow)
                .children([words, next, done]);
            let metrics = theme
                .metrics
                .field
                .unwrap_or_else(|| rune_kit::FieldMetrics::kit(theme));
            let radius = metrics.radius;
            let box_ = col()
                .key("note-review")
                .w_full()
                .radius(radius)
                .clip_rounded(radius)
                .fill(theme.c.bg_base)
                .children([
                    strip,
                    strike(input.plain().build(theme), &look.strikes, &jumps),
                ]);
            if edit.focused {
                box_.outline(
                    metrics.focus_width,
                    metrics.focus_offset,
                    theme.c.border_focus,
                )
            } else {
                box_.border(1.0, theme.c.border_base)
            }
        }
    };
    field(theme, label, input)
}

/// What a key does here and not in any other field. False if nothing.
fn press_key(edit: &mut TextEdit, key: &KeyEvent, tx: &Tx) -> bool {
    // Return and Tab can choose a word that is being composed.
    if edit.is_composing() || edit.has_extra_carets() {
        return false;
    }
    let Mods {
        shift, cmd, alt, ..
    } = key.mods;
    match key.key {
        Key::Enter if key.mods.is_empty() => writing::next_item(edit),
        Key::Tab if !cmd && !alt && !key.mods.ctrl => writing::move_items(edit, !shift),
        _ if cmd && !alt => {
            // Shift changes what a digit types, differently on each keyboard.
            let pressed = |c: char| match shift {
                true => c.is_ascii_digit() && tx.physical_key() == Some(shortcut(c).key),
                false => key.key == Key::Command(c),
            };
            let format = Format::ALL.iter().find(|(_, c)| pressed(*c));
            format.is_some_and(|(format, ..)| format.toggle(edit))
        }
        _ => false,
    }
}

fn shortcut(key: char) -> Shortcut {
    let shift = if key.is_ascii_digit() { "shift+" } else { "" };
    let shortcut = format!("mod+{shift}{key}").parse();
    shortcut.expect("a letter or a digit makes a shortcut")
}

/// Decorations that `TextArea` doesn't pass to the field inside it.
fn strike(mut el: El, ranges: &[Strike], jumps: &[TextHighlight]) -> El {
    let children = std::mem::take(&mut el.children).into_iter();
    el.children = children.map(|child| strike(child, ranges, jumps)).collect();
    el.strikes(ranges.iter().copied())
        .text_highlights(jumps.iter().cloned())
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
    /// Where the checkboxes start.
    tasks: Vec<usize>,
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

        let mut look = Self {
            layouts: vec![LineLayout::default(); lines.len()],
            ..Self::default()
        };
        let mut quotes = 0;
        // The number of the next item in each open list.
        let mut lists = Vec::new();
        // The open link: its address, and its label so far.
        let mut link: Option<(String, Option<Range<usize>>)> = None;
        for (event, range) in events(source) {
            if let Some((_, label)) = &mut link
                && !matches!(event, Event::End(TagEnd::Link))
            {
                let start = label.as_ref().map_or(range.start, |label| label.start);
                *label = Some(start..range.end);
            }
            let text = &source[range.clone()];
            if let Some(inner) = inner(&event, source, &range) {
                if event == Event::Start(Tag::Strikethrough) {
                    look.strikes.push((inner.start, inner.end, None));
                }
                let style = |span: Span| match event {
                    Event::Start(Tag::Strong) => span.bold(),
                    Event::Start(Tag::Emphasis) => span.italic(),
                    Event::Code(_) => span.mono().size(size - 1.0).bg(theme.c.pressed, 2.0),
                    _ => span,
                };
                look.inline(source, &range, inner, touched(&range), style);
            }
            match event {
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
                    if !touched(&line_at(source, range.start)) {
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
                    let quoted = lines_of(source, range.start, end);
                    for (line, whole) in (line(range.start)..).zip(quoted) {
                        look.layouts[line].first_line_x += 12.0;
                        look.layouts[line].wrap_x += 12.0;
                        let start = whole.start.max(range.start);
                        let rest = unquoted(&source[start..whole.end]);
                        if !touched(&whole) {
                            look.hidden.push(start..whole.end - rest.len());
                        }
                    }
                }
                Event::End(TagEnd::BlockQuote(_)) => quotes -= 1,
                Event::Start(Tag::List(first)) => lists.push(first),
                Event::End(TagEnd::List(_)) => _ = lists.pop(),
                Event::Start(Tag::Item) => {
                    let line = line(range.start);
                    let whole = line_at(source, range.start);
                    let number = lists.last_mut().and_then(Option::as_mut).map(|next| {
                        *next += 1;
                        *next - 1
                    });
                    let Some(marker) = Marker::of(&source[range.start..whole.end]) else {
                        continue;
                    };
                    let shown = touched(&whole);
                    let Marker { sign, space, task } = marker;
                    let task_at = range.start + sign.len() + space.len();
                    let drawn = match number {
                        _ if shown => format!("{sign}{space}"),
                        // An item added or moved leaves the numbers after it as they were.
                        Some(number) => format!("{number}{}{space}", &sign[sign.len() - 1..]),
                        None if task.is_empty() => format!("•{space}"),
                        None => String::new(),
                    };
                    let task_drawn = match task {
                        "" => "",
                        _ if shown => task,
                        "[ ] " => "☐ ",
                        _ => "☑ ",
                    };
                    let before = &source[whole.start..range.start];
                    let before = if shown { before } else { unquoted(before) };
                    let wide = width(before) + width(&drawn) + width(task_drawn);
                    look.layouts[line].wrap_x += wide * size;
                    if !shown {
                        look.marks.push((range.start..task_at, drawn));
                    }
                    if !task.is_empty() {
                        look.tasks.push(task_at);
                        if !shown {
                            look.marks.push((task_at..task_at + 4, task_drawn.into()));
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
