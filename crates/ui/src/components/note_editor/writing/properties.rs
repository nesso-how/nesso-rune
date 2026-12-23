//! Whatever the note and the selection, no format, move, or Return loses a letter.

use super::*;
use proptest::{
    collection::vec,
    prelude::*,
    sample::{Index, select},
};

/// Some lines, with pairs of signs around stretches of them that can cross.
fn note() -> impl Strategy<Value = String> {
    let starts = select(vec![
        "", "", "", "- ", "  - ", "1. ", "   - ", "- [ ] ", "> ", "-", "2.",
    ]);
    let words = vec(select(vec!["ab", "cd", "é", "1990."]), 1..3);
    let line = (starts, words).prop_map(|(start, words)| [&[start], &words[..], &["\n"]].concat());
    let signs = select(vec!["**", "**", "__", "__", "*", "_", "`"]);
    let pair = (signs, any::<Index>(), any::<Index>());
    (vec(line, 1..5), vec(pair, 0..6)).prop_map(|(lines, pairs)| {
        let mut pieces: Vec<_> = lines.concat().into_iter().map(String::from).collect();
        for (sign, one, other) in pairs {
            let (one, other) = (one.index(pieces.len()), other.index(pieces.len()));
            pieces[one.min(other)].insert_str(0, sign);
            pieces[one.max(other)].push_str(sign);
        }
        pieces.concat()
    })
}

fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_alphabetic()).collect()
}

proptest! {
    // About a second. Fewer rarely find what they are for: bold in bold, over several lines.
    #![proptest_config(ProptestConfig::with_cases(16384))]

    #[test]
    fn no_command_loses_a_letter(
        note in note(),
        ends in any::<[Index; 2]>(),
        command in 0..9_usize,
    ) {
        let places: Vec<_> = note.char_indices().map(|(at, _)| at).chain([note.len()]).collect();
        let [from, to] = ends.map(|end| *end.get(&places));
        let mut edit = TextEdit::new(note.clone());
        edit.set_selection(from.min(to), from.max(to));
        match command {
            6 => _ = move_items(&mut edit, true),
            7 => _ = move_items(&mut edit, false),
            8 => {
                edit.set_selection(to, to);
                next_item(&mut edit);
            }
            format => _ = Format::ALL[format].0.toggle(&mut edit),
        }
        prop_assert_eq!(letters(&edit.text), letters(&note));
    }
}
