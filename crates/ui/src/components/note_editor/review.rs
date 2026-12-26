use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::Arc,
};

use rune_kit::headless::diff::{FileDiff, LineKind, word_diff_ranges};

/// What was written apart, from the point of view of this computer.
#[derive(PartialEq, Eq)]
pub struct OriginalTexts {
    pub here: Option<Arc<str>>,
    /// Most recent first.
    pub elsewhere: Vec<Arc<str>>,
    pub several: bool,
}

pub(super) struct Review {
    pub originals: OriginalTexts,
    /// Whole lines from elsewhere, with any word changes relative to the local original.
    foreign: BTreeMap<String, Vec<Range<usize>>>,
    source: String,
    pub lines: Vec<Range<usize>>,
    pub words: Vec<Range<usize>>,
    pub places: Vec<usize>,
}

impl Review {
    pub fn new(originals: OriginalTexts) -> Self {
        let here = originals.here.as_deref().unwrap_or_default();
        let size = here.len()
            + originals
                .elsewhere
                .iter()
                .map(|text| text.len())
                .sum::<usize>();
        let mut foreign = BTreeMap::new();
        if size <= super::LONGEST {
            let local: BTreeSet<_> = here.lines().collect();
            for other in &originals.elsewhere {
                for line in other
                    .lines()
                    .filter(|line| !line.trim().is_empty() && !local.contains(line))
                {
                    foreign.entry(line.to_owned()).or_insert_with(Vec::new);
                }
            }
            // Rune pairs changes between equal lines, rereading the local note for each comparison.
            let compared = size
                + here
                    .len()
                    .saturating_mul(originals.elsewhere.len().saturating_sub(1));
            if !foreign.is_empty() && !here.is_empty() && compared <= 16_000 {
                for other in originals.elsewhere.iter().rev() {
                    let diff = FileDiff::from_texts_with_context("", here, other, 1);
                    for hunk in diff.hunks {
                        for line in hunk
                            .lines
                            .iter()
                            .filter(|line| line.kind == LineKind::Added)
                        {
                            let Some(words) = foreign.get_mut(line.text.as_str()) else {
                                continue;
                            };
                            let Some(pair) = line.pair.map(|i| &hunk.lines[i].text) else {
                                continue;
                            };
                            if line.text.len().max(pair.len()) <= 1_000 {
                                *words = word_diff_ranges(pair, &line.text).1;
                            }
                        }
                    }
                }
            }
        }
        Self {
            originals,
            foreign,
            source: String::new(),
            lines: Vec::new(),
            words: Vec::new(),
            places: Vec::new(),
        }
    }

    pub fn show(&mut self, source: &str) {
        // Keep the ranges through changes of focus, selection, and layout.
        let source = if source.len() <= super::LONGEST && !self.foreign.is_empty() {
            source
        } else {
            ""
        };
        if self.source == source {
            return;
        }
        self.source.clear();
        self.source.push_str(source);
        self.lines.clear();
        self.words.clear();
        self.places.clear();
        let mut start = 0;
        let mut continuing = false;
        for line in source.split_inclusive('\n') {
            let text = line
                .strip_suffix('\n')
                .map_or(line, |it| it.strip_suffix('\r').unwrap_or(it));
            let marks = self.foreign.get(text);
            if let Some(words) = marks {
                if !continuing {
                    self.places
                        .push(start + words.first().map_or(0, |it| it.start));
                }
                self.lines.push(start..start + text.len());
                self.words
                    .extend(words.iter().map(|it| start + it.start..start + it.end));
            }
            continuing = marks.is_some();
            start += line.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn review(here: Option<&str>, elsewhere: &[&str]) -> Review {
        Review::new(OriginalTexts {
            here: here.map(Into::into),
            elsewhere: elsewhere.iter().map(|&it| it.into()).collect(),
            several: elsewhere.len() > 1,
        })
    }

    fn marked<'a>(source: &'a str, ranges: &[Range<usize>]) -> Vec<&'a str> {
        ranges.iter().map(|it| &source[it.clone()]).collect()
    }

    #[test]
    fn highlights_follow_only_the_lines_from_elsewhere_as_the_note_changes() {
        let mut review = review(
            Some("Same\nCafé ☕ is open Tuesday from noon.\nSame again\nHere alone"),
            &[
                "Same\r\nCafé 🍵 is open Friday from noon.\r\nSame again\r\nHere alone\r\nElsewhere alone",
            ],
        );
        let source = "Same\r\nCafé ☕ is open Tuesday from noon.\r\nCafé 🍵 is open Friday from noon.\r\nSame again\r\nHere alone\r\nElsewhere alone";
        review.show(source);
        assert_eq!(
            marked(source, &review.lines),
            ["Café 🍵 is open Friday from noon.", "Elsewhere alone"]
        );
        assert_eq!(marked(source, &review.words), ["🍵", "Friday"]);
        assert_eq!(
            review.places,
            [
                source.find('🍵').expect("the changed emoji"),
                source.find("Elsewhere").expect("the added line")
            ]
        );

        let source = "A new line\nElsewhere alone\nCafé 🍵 is open Saturday from noon.";
        review.show(source);
        assert_eq!(marked(source, &review.lines), ["Elsewhere alone"]);
        assert!(review.words.is_empty());
        review.show("");
        assert!(review.lines.is_empty() && review.words.is_empty() && review.places.is_empty());
    }

    #[test]
    fn without_a_local_original_there_is_no_word_comparison() {
        let mut review = review(None, &["first", "second"]);
        let source = "first\nsecond";
        review.show(source);
        assert_eq!(marked(source, &review.lines), ["first", "second"]);
        assert!(review.words.is_empty());
        assert_eq!(review.places, [0]);
    }

    #[test]
    fn long_notes_skip_words_and_then_lines() {
        let here = "local\n".repeat(4_000);
        let mut review = review(Some(&here), &["remote"]);
        review.show("remote");
        assert_eq!(review.lines, vec![0..6]);
        assert!(review.words.is_empty());
        review.show(&"remote\n".repeat(super::super::LONGEST / 6));
        assert!(review.lines.is_empty());
    }
}
