//! What a key, a click, or a paste does to the Markdown of a note. Each is one undo step, and
//! changes only what it is about.

use std::ops::Range;

use crate::t;
use rune::TextEdit;
use rune_markdown::{Event, Options, Parser, Tag};

/// What is in a Markdown text, and where.
pub fn events(source: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_AUTOLINKS;
    Parser::new_ext(source, options).into_offset_iter()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Code,
    Bullets,
    Numbers,
    Tasks,
}

impl Format {
    /// Each with the key that goes with the command key, and Shift if it is a digit.
    pub const ALL: [(Self, char); 6] = [
        (Self::Bold, 'b'),
        (Self::Italic, 'i'),
        (Self::Code, 'e'),
        (Self::Bullets, '8'),
        (Self::Numbers, '7'),
        (Self::Tasks, '9'),
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Bold => t!("format.bold"),
            Self::Italic => t!("format.italic"),
            Self::Code => t!("format.code"),
            Self::Bullets => t!("format.bullets"),
            Self::Numbers => t!("format.numbers"),
            Self::Tasks => t!("format.tasks"),
        }
    }

    /// Gives this format to the selection, or takes it away if it has it. True, as the
    /// key is taken even if it changes nothing.
    pub fn toggle(self, edit: &mut TextEdit) -> bool {
        edit.finish_composition();
        match self {
            Self::Bold => toggle_inline(edit, self, "**"),
            Self::Italic => toggle_inline(edit, self, "*"),
            Self::Code => toggle_inline(edit, self, "`"),
            Self::Bullets | Self::Numbers | Self::Tasks => toggle_list(edit, self),
        }
        true
    }
}

/// The start of a list item.
#[derive(Clone, Copy)]
pub struct Marker<'a> {
    /// `-` or `12.`, without the spaces after it.
    pub sign: &'a str,
    /// Only an empty item can have none.
    pub space: &'a str,
    /// `[ ] ` or `[x] `, or nothing.
    pub task: &'a str,
}

impl<'a> Marker<'a> {
    pub fn of(text: &'a str) -> Option<Self> {
        let unnumbered = text.trim_start_matches(|c: char| c.is_ascii_digit());
        let bullet = unnumbered.len() == text.len();
        let signs = if bullet { "-*+" } else { ".)" };
        let after = unnumbered.strip_prefix(|c| signs.contains(c))?;
        let rest = after.trim_start_matches(' ');
        let (sign, after) = text.split_at(text.len() - after.len());
        let space = &after[..after.len() - rest.len()];
        let task = rest.get(..4).unwrap_or_default();
        let is_task = ["[ ] ", "[x] ", "[X] "].contains(&task);
        let task = if is_task { task } else { "" };
        (!space.is_empty() || rest.is_empty()).then_some(Self { sign, space, task })
    }

    pub fn len(&self) -> usize {
        self.sign.len() + self.space.len() + self.task.len()
    }

    /// `None` for a bullet.
    pub fn number(&self) -> Option<u64> {
        self.sign[..self.sign.len() - 1].parse().ok()
    }

    fn format(&self) -> Format {
        match self.number() {
            _ if !self.task.is_empty() => Format::Tasks,
            Some(_) => Format::Numbers,
            None => Format::Bullets,
        }
    }

    /// The sign of the item after this one.
    fn next(&self) -> String {
        let (_, dot) = self.sign.split_at(self.sign.len() - 1);
        let number = self.number().map(|number| (number + 1).to_string());
        number.unwrap_or_default() + dot
    }
}

type Change = (Range<usize>, String);

/// Where a place in the text is after the changes. What is added there goes before it if `after`.
fn moved(changes: &[Change], at: usize, after: bool) -> usize {
    changes.iter().fold(at, |to, (range, text)| {
        if range.end < at || range.end == at && (after || !range.is_empty()) {
            to + text.len() - range.len()
        } else {
            to - at.saturating_sub(range.start)
        }
    })
}

/// Makes the changes, in order and apart from each other, keeping the same text selected.
fn apply(edit: &mut TextEdit, changes: &[Change]) {
    let (from, to) = edit.range();
    let selection = (moved(changes, from, true), moved(changes, to, from == to));
    edit.undo_group(|edit| {
        for (range, text) in changes.iter().rev() {
            edit.set_selection(range.start, range.end);
            edit.insert(text);
        }
        edit.set_selection(selection.0, selection.1);
    });
}

/// Without the line break.
pub fn line_at(source: &str, at: usize) -> Range<usize> {
    let start = source[..at].rfind('\n').map_or(0, |at| at + 1);
    let end = source[at..].find('\n').map_or(source.len(), |to| at + to);
    start..end
}

/// The lines a range is on, without one it only reaches the start of.
pub fn lines_of(source: &str, from: usize, to: usize) -> Vec<Range<usize>> {
    let to = to - usize::from(from < to && source[..to].ends_with('\n'));
    let mut lines = vec![line_at(source, from)];
    while let Some(last) = lines.last().filter(|last| last.end < to) {
        lines.push(line_at(source, last.end + 1));
    }
    lines
}

/// Where a line starts after its indentation and quote markers, and its list marker.
fn start_of<'a>(source: &'a str, line: &Range<usize>) -> (usize, Option<Marker<'a>>) {
    let text = source[line.clone()].trim_start_matches([' ', '\t', '>']);
    (line.end - text.len(), Marker::of(text))
}

struct Item<'a> {
    /// From its marker to the end of the items in it.
    range: Range<usize>,
    line: Range<usize>,
    /// What comes before the marker.
    indent: &'a str,
    marker: Marker<'a>,
    /// Where the item it is in is among all.
    parent: Option<usize>,
}

fn items(source: &str) -> Vec<Item<'_>> {
    let mut items: Vec<Item> = Vec::new();
    for (event, range) in events(source) {
        let line = line_at(source, range.start);
        let marker = Marker::of(&source[range.start..line.end]);
        if let (Event::Start(Tag::Item), Some(marker)) = (event, marker) {
            let parent = items.iter().rposition(|item| contains(&item.range, &range));
            let indent = &source[line.start..range.start];
            items.push(Item {
                range,
                line,
                indent,
                marker,
                parent,
            });
        }
    }
    items
}

/// Return in a list starts its next item, and in an empty one ends the list, or moves out of the
/// inner one. False outside a list.
pub fn next_item(edit: &mut TextEdit) -> bool {
    let source = edit.text.clone();
    let (from, to) = edit.range();
    let line = line_at(&source, from);
    let items = items(&source);
    let Some(item) = items.iter().rfind(|item| item.line == line) else {
        return false;
    };
    let text = item.range.start + item.marker.len();
    if from < text {
        return false;
    }
    if from == to && source[text..line.end].trim().is_empty() {
        if item.parent.is_some() {
            return move_items(edit, false);
        }
        apply(edit, &[(item.range.start..line.end, String::new())]);
        return true;
    }
    let Marker { space, task, .. } = item.marker;
    let task = if task.is_empty() { "" } else { "[ ] " };
    let (indent, sign) = (item.indent, item.marker.next());
    edit.insert(&format!("\n{indent}{sign}{space}{task}"));
    true
}

/// Moves the selected items, with those in them, into the item before them or out of the one they
/// are in, if there is one. False outside a list.
pub fn move_items(edit: &mut TextEdit, deeper: bool) -> bool {
    let source = edit.text.clone();
    let (from, to) = edit.range();
    let line = line_at(&source, from);
    let items = items(&source);
    let Some(at) = items.iter().rposition(|item| item.line == line) else {
        return false;
    };
    let mut changes = Vec::new();
    let mut moving = Vec::new();
    for (i, item) in items.iter().enumerate().skip(at) {
        if i > at && item.line.start >= to {
            break;
        }
        // An item in another selected one goes with it, or stays with it.
        if item.parent.is_some_and(|parent| parent >= at) {
            continue;
        }
        let before = |other: &usize| items[*other].parent == item.parent && !moving.contains(other);
        let into = match deeper {
            true => (0..i).rfind(before),
            false => item.parent,
        };
        let Some(into) = into else { continue };
        moving.push(i);
        let Item { indent, marker, .. } = items[into];
        let start = match deeper {
            true => {
                let width = " ".repeat(marker.sign.len() + marker.space.len().max(1));
                // Another number can't start a list under a text.
                let sign = item.marker.number().map_or(item.marker.sign, |_| "1.");
                format!("{indent}{width}{sign}")
            }
            false => indent.to_owned() + &marker.next(),
        };
        let old = item.line.start..item.range.start + item.marker.sign.len();
        let wider = " ".repeat(start.len().saturating_sub(old.len()));
        let narrower = old.len().saturating_sub(start.len());
        changes.push((old, start));
        let whole = trimmed(&source, item.range.clone());
        for line in lines_of(&source, whole.start, whole.end).iter().skip(1) {
            let text = start_of(&source, line).0;
            let before = &source[line.start..text];
            let spaces = before.len() - before.trim_end_matches(' ').len();
            if !line.is_empty() {
                changes.push((text - narrower.min(spaces)..text, wider.clone()));
            }
        }
    }
    apply(edit, &changes);
    true
}

fn toggle_list(edit: &mut TextEdit, format: Format) {
    let source = edit.text.clone();
    let (from, to) = edit.range();
    let mut lines = lines_of(&source, from, to);
    if lines.len() > 1 {
        lines.retain(|line| !source[line.clone()].trim().is_empty());
    }
    let items = items(&source);
    let starts = lines.iter().map(|line| {
        let (start, marker) = start_of(&source, line);
        // What looks like a marker can be a text.
        let is_item = items.iter().any(|item| item.range.start == start);
        (start, marker.filter(|_| is_item))
    });
    let starts: Vec<_> = starts.collect();
    let has = |marker: &Option<Marker>| marker.is_some_and(|marker| marker.format() == format);
    let remove = starts.iter().all(|(_, marker)| has(marker));
    // An item that is so already stays, with its number or its tick.
    let changed = (1..)
        .zip(starts)
        .filter(|(_, (_, marker))| remove || !has(marker));
    let changes = changed.map(|(number, (start, marker))| {
        let new = match format {
            _ if remove => String::new(),
            Format::Numbers => format!("{number}. "),
            Format::Tasks => "- [ ] ".into(),
            _ => "- ".into(),
        };
        (start..start + marker.map_or(0, |marker| marker.len()), new)
    });
    apply(edit, &changes.collect::<Vec<_>>());
}

/// Ticks the checkbox that starts here, or clears it. The cursor stays where it is.
pub fn toggle_task(edit: &mut TextEdit, at: usize) -> bool {
    edit.finish_composition();
    let inside = at + 1..at + 2;
    let new = match edit.text.get(inside.clone()) {
        Some(" ") => "x",
        _ => " ",
    };
    apply(edit, &[(inside, new.into())]);
    true
}

/// The text of a formatted range, without the syntax around it.
pub fn inner(event: &Event, source: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let text = &source[range.clone()];
    let repeated = |c: char| text.len() - text.trim_start_matches(c).len();
    let around = match event {
        Event::Start(Tag::Strong) => 2,
        Event::Start(Tag::Emphasis) => 1,
        Event::Start(Tag::Strikethrough) => repeated('~'),
        Event::Code(_) => repeated('`'),
        _ => return None,
    };
    Some(range.start + around..range.end - around)
}

/// A formatted range of the text.
struct Inline {
    /// `None` for a link and for what has no command here.
    format: Option<Format>,
    outer: Range<usize>,
    /// Without its syntax, if it has a command.
    inner: Range<usize>,
}

impl Inline {
    fn without_syntax(&self) -> [Change; 2] {
        let (outer, inner) = (&self.outer, &self.inner);
        [outer.start..inner.start, inner.end..outer.end].map(|range| (range, String::new()))
    }
}

fn inlines(source: &str) -> Vec<Inline> {
    let inlines = events(source).filter_map(|(event, outer)| {
        let format = match event {
            Event::Start(Tag::Strong) => Some(Format::Bold),
            Event::Start(Tag::Emphasis) => Some(Format::Italic),
            Event::Code(_) => Some(Format::Code),
            Event::Start(Tag::Link { .. } | Tag::Strikethrough) => None,
            _ => return None,
        };
        let inner = inner(&event, source, &outer).filter(|_| format.is_some());
        let inner = inner.unwrap_or(outer.clone());
        Some(Inline {
            format,
            outer,
            inner,
        })
    });
    inlines.collect()
}

fn contains(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start <= b.start && b.end <= a.end
}

fn trimmed(source: &str, range: Range<usize>) -> Range<usize> {
    let text = &source[range.clone()];
    let start = range.end - text.trim_start().len();
    start..(range.start + text.trim_end().len()).max(start)
}

/// The selection without the spaces around it.
fn selected(edit: &TextEdit) -> Range<usize> {
    let (from, to) = edit.range();
    trimmed(&edit.text, from..to)
}

/// The words of a line that are in the range, without what makes it a heading, an item, or a quote.
fn words_of(source: &str, line: &Range<usize>, range: &Range<usize>) -> Option<Range<usize>> {
    let (start, marker) = start_of(source, line);
    // Without a space it can be a text, such as a year.
    let marker = marker.filter(|marker| !marker.space.is_empty());
    let start = start + marker.map_or(0, |marker| marker.len());
    let text = &source[start..line.end];
    let heading = Some(text.trim_start_matches('#')).filter(|text| text.starts_with(' '));
    let text = heading.unwrap_or(text);
    let end = range.end.min(line.end);
    let words = trimmed(source, range.start.max(line.end - text.len()).min(end)..end);
    // Not the fence of a code, or a rule.
    let has_words = source[words.clone()].contains(char::is_alphanumeric);
    has_words.then_some(words)
}

/// On the selected part of each line, or on the word the cursor is inside.
fn toggle_inline(edit: &mut TextEdit, format: Format, syntax: &str) {
    let source = &edit.text;
    let mut range = selected(edit);
    if edit.range().0 == edit.range().1 {
        let word = |c: char| c.is_alphanumeric();
        let (before, after) = source.split_at(range.start);
        range.start = before.trim_end_matches(word).len();
        range.end += after.len() - after.trim_start_matches(word).len();
        if range.start == before.len() || range.end == before.len() {
            return;
        }
    }
    let lines = lines_of(source, range.start, range.end);
    let several = lines.len() > 1;
    let words = |line| words_of(source, line, &range);
    let mut parts = match several {
        true => lines.iter().filter_map(words).collect(),
        false => vec![range.clone()],
    };
    let inlines = inlines(source);
    let formatted = |part: &Range<usize>| {
        inlines.iter().rposition(|inline| {
            // The selection of several lines can start or end in the syntax.
            let within = several && contains(&inline.outer, part) || contains(&inline.inner, part);
            inline.format == Some(format) && (within || inline.outer == *part)
        })
    };
    let mut remove: Vec<_> = parts.iter().filter_map(formatted).collect();
    if remove.len() == parts.len() {
        remove.sort_unstable();
        remove.dedup();
        let syntax = remove.iter().flat_map(|&at| inlines[at].without_syntax());
        let mut changes: Vec<_> = syntax.collect();
        // One can be inside another.
        changes.sort_by_key(|(range, _)| range.start);
        apply(edit, &changes);
    } else {
        parts.retain(|part| formatted(part).is_none());
        surround(edit, &parts, Some(format), syntax, syntax);
    }
}

/// Puts the syntax of a format, or of a link, around parts of the text, and takes away the same
/// format inside them. False, changing nothing, if that wouldn't give the format to all of them or
/// would break another.
fn surround(
    edit: &mut TextEdit,
    parts: &[Range<usize>],
    format: Option<Format>,
    open: &str,
    close: &str,
) -> bool {
    let before = inlines(&edit.text);
    let within = |inline: &&Inline| parts.iter().any(|part| contains(part, &inline.outer));
    let inside = before.iter().filter(within);
    let inside = inside.filter(|inline| inline.format == format);
    let mut changes: Vec<Change> = inside.flat_map(Inline::without_syntax).collect();
    for part in parts {
        changes.push((part.start..part.start, open.into()));
        changes.push((part.end..part.end, close.into()));
    }
    changes.sort_by_key(|(range, _)| (range.start, range.end));

    let mut result = edit.text.clone();
    for (range, text) in changes.iter().rev() {
        result.replace_range(range.clone(), text);
    }
    let after = inlines(&result);
    // Nothing in a code has a format.
    let lost = |inline: &&Inline| {
        within(inline) && (format == Some(Format::Code) || inline.format == format)
    };
    let kept = before.len() - before.iter().filter(lost).count();
    let given = |part: &Range<usize>| {
        let part = moved(&changes, part.start, true)..moved(&changes, part.end, false);
        let mut same = after.iter().filter(|inline| inline.format == format);
        same.any(|inline| contains(&inline.outer, &part))
    };
    let good = after.len() == kept + parts.len() && parts.iter().all(given);
    if good {
        apply(edit, &changes);
    }
    good
}

/// An address pasted over some text makes it a link. False if it is to be pasted as it is.
pub fn paste_link(edit: &mut TextEdit, pasted: &str) -> bool {
    let is_address = |text: &str| {
        let mut starts = ["https://", "http://", "mailto:"].iter();
        starts.any(|start| text.starts_with(start)) && !text.contains(char::is_whitespace)
    };
    let (address, label) = (pasted.trim(), selected(edit));
    let text = &edit.text[label.clone()];
    if text.is_empty() || text.contains('\n') || !is_address(address) || is_address(text) {
        return false;
    }
    let close = match address.contains(['(', ')']) {
        true => format!("](<{address}>)"),
        false => format!("]({address})"),
    };
    let end = label.end + 1 + close.len();
    let done = surround(edit, &[label], None, "[", &close);
    if done {
        edit.set_selection(end, end);
    }
    done
}

#[cfg(test)]
mod properties;

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks what it makes of a text with `|` at each end of the selection, in one undo step.
    fn check(source: &str, expected: &str, act: impl Fn(&mut TextEdit)) {
        let marks: Vec<_> = source.match_indices('|').map(|(at, _)| at).collect();
        let mut edit = TextEdit::new(source.replace('|', ""));
        edit.set_selection(marks[0], marks[marks.len() - 1] + 1 - marks.len());
        let before = edit.text.clone();
        act(&mut edit);
        let (from, to) = edit.range();
        let mut text = edit.text.clone();
        text.insert(to, '|');
        if from < to {
            text.insert(from, '|');
        }
        assert_eq!(text, expected, "from {source}");
        edit.undo();
        assert_eq!(edit.text, before);
        assert_eq!(edit.history_len().0, 0, "{source}");
    }

    #[test]
    fn a_format_goes_on_and_off() {
        use Format::{Bold, Code, Italic};
        let cases = [
            (Bold, "a |b| c", "a **|b|** c"),
            (Bold, "a |**b**| c", "a |b| c"),
            (Bold, "a| b |c", "a| **b** |c"),
            (Code, "a |b|", "a `|b|`"),
            (Bold, "**a |b| c**", "a |b| c"),
            (Bold, "__a |b| c__", "a |b| c"),
            (Bold, "|a **b** c|", "**|a b c|**"),
            (Bold, "a|b c", "**a|b** c"),
            (Bold, "**a|b c**", "a|b c"),
            (Italic, "**|a|** b", "***|a|*** b"),
            (Bold, "|*a*|", "**|*a*|**"),
            (Bold, "|[a](b)|", "**|[a](b)|**"),
            (Bold, "[|a|](b)", "[**|a|**](b)"),
            (Code, "|a **b**|", "`|a **b**|`"),
            (Bold, "|- a\n\n> 1. b |\nc", "|- **a**\n\n> 1. **b** |\nc"),
            (
                Bold,
                "- [ ] a |b\n# c\n---\nd| e",
                "- [ ] a **|b**\n# **c**\n---\n**d|** e",
            ),
            (Bold, "|a\n- **b**\nc **d**|", "**|a**\n- **b**\n**c d|**"),
            (Bold, "- **a |b**\n- **c**|", "- a |b\n- c|"),
            (Bold, "**a| |b**", "a| |b"),
            (Bold, "|**a\nb**\n\n**c**|", "|a\nb\n\nc|"),
            (Bold, "|a\n1990.|", "**|a**\n**1990.|**"),
            (Bold, "|**a\n__b__\nc**|", "|a\nb\nc|"),
            (Bold, "**a|a\n__b__\nc|c**", "a|a\nb\nc|c"),
        ];
        for (format, source, expected) in cases {
            check(source, expected, |e| _ = format.toggle(e));
        }
        for (format, source) in [
            (Bold, "a| b"),
            (Italic, "|a **b| c**"),
            (Italic, "a `b|c|`"),
            (Bold, "|[a|](b)"),
            (Italic, "|a\nb **c| d**"),
        ] {
            check(source, source, |e| _ = format.toggle(e));
        }
    }

    #[test]
    fn lines_become_a_list_and_back() {
        use Format::{Bullets, Numbers, Tasks};
        let cases = [
            (Bullets, "a|", "- a|"),
            (Bullets, "- a|", "a|"),
            (Numbers, "|a\n\n- b\n|c", "1. |a\n\n2. b\n|c"),
            (Numbers, "1. a\nb|", "1. a\n1. b|"),
            (Tasks, "|- [x] a\nb|", "|- [x] a\n- [ ] b|"),
            (Numbers, "|1. a\nb|", "|1. a\n2. b|"),
            (Tasks, "> 1. a|", "> - [ ] a|"),
            (Tasks, "- [x] a|\n- b", "a|\n- b"),
            (Bullets, "- [x] a|", "- a|"),
            // Only 1 starts a list under a text.
            (Numbers, "a\n2. b|", "a\n1. 2. b|"),
            (Numbers, "a\n1990.|", "a\n1. 1990.|"),
        ];
        for (format, source, expected) in cases {
            check(source, expected, |e| _ = format.toggle(e));
        }
    }

    #[test]
    fn return_goes_on_with_a_list_until_an_empty_item() {
        let cases = [
            ("- a|b", "- a\n- |b"),
            ("* a |b| c", "* a \n* | c"),
            ("9. a|\n10. b", "9. a\n10. |\n10. b"),
            ("> - [x] a|", "> - [x] a\n> - [ ] |"),
            ("- a\n- |", "- a\n|"),
            ("- a\n- [ ] |", "- a\n|"),
            ("- a\n-|", "- a\n|"),
            ("1. a\n2.|", "1. a\n|"),
            ("1. a\n   - b\n   - |\n2. c", "1. a\n   - b\n2. |\n2. c"),
        ];
        for (source, expected) in cases {
            check(source, expected, |e| assert!(next_item(e)));
        }
        for source in ["a|", "|- a", "- a\n\nb|", "```\n- a|\n```", "|"] {
            check(source, source, |e| assert!(!next_item(e)));
        }
    }

    #[test]
    fn an_item_moves_with_those_in_it() {
        let cases = [
            (true, "- a\n- b|", "- a\n  - b|"),
            (true, "- a|\n- b", "- a|\n- b"),
            (
                true,
                "1. a\n2. b|\n   - c\n3. d",
                "1. a\n   1. b|\n      - c\n3. d",
            ),
            (true, "1. a\n   1. b\n2. c|", "1. a\n   1. b\n   1. c|"),
            (true, "- a\n- |b\n- c|\n- d", "- a\n  - |b\n  - c|\n- d"),
            (true, "> - a\n> - b|", "> - a\n>   - b|"),
            (false, "1. a\n   - b|\n     - c", "1. a\n2. b|\n   - c"),
            (false, "- a|", "- a|"),
            (true, "-\n- a|", "-\n  - a|"),
            (
                false,
                "1. a\n   - |b\n   - c|\n2. d",
                "1. a\n2. |b\n2. c|\n2. d",
            ),
            (
                false,
                "- a\n  - b\n    - |c\n      d\n  - e|",
                "- a\n  - b\n  - |c\n    d\n- e|",
            ),
            // What is in an item that can't move stays in it.
            (false, "- |a\n  - b|", "- |a\n  - b|"),
            (true, "- |a\n  - b\n  - c|", "- |a\n  - b\n  - c|"),
            (
                true,
                "- a\n  - b\n  - |c\n- d\n  - e|",
                "- a\n  - b\n    - |c\n  - d\n    - e|",
            ),
        ];
        for (deeper, source, expected) in cases {
            check(source, expected, |e| assert!(move_items(e, deeper)));
        }
        for source in ["a|", "- a\nb|", "- a\n  - b\n\n|"] {
            check(source, source, |e| assert!(!move_items(e, true)));
        }
    }

    #[test]
    fn a_box_is_ticked_without_moving_the_cursor() {
        check("- [ ] a|b", "- [x] a|b", |e| _ = toggle_task(e, 2));
        check("|- [X] ab|", "|- [ ] ab|", |e| _ = toggle_task(e, 2));
    }

    #[test]
    fn an_address_pasted_over_text_makes_a_link() {
        let address = "https://nesso.how";
        for (source, text, expected) in [
            ("|a |b", address, "[a](https://nesso.how)| b"),
            ("**|a|**", address, "**[a](https://nesso.how)|**"),
            ("|a|", "http://a.b/c_(d)\n", "[a](<http://a.b/c_(d)>)|"),
            ("|a|", "http://a.b/c)", "[a](<http://a.b/c)>)|"),
        ] {
            check(source, expected, |e| assert!(paste_link(e, text)));
        }
        for (source, text) in [
            ("a|", address),
            ("|a|", "https://a b"),
            ("|http://a.b|", address),
            ("`a |b|`", address),
            ("|a\nb|", address),
            ("[a |b| c](d)", address),
        ] {
            check(source, source, |e| assert!(!paste_link(e, text)));
        }
    }
}
