//! What is kept of each record, deleted ones too, so that computers can join what they wrote in any
//! order: each value with when and where it was written.

use crate::{Name, Value};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    sync::Arc,
    vec,
    vec::Vec,
};
use core::iter;

/// The id of a computer in this document. Two must never have the same, or their changes couldn't
/// be told apart.
pub type Computer = Arc<str>;
/// Up to when what each computer wrote was seen.
pub type Seen = BTreeMap<Computer, i64>;
/// The texts of a note, each with when and where it was written.
pub type Originals = BTreeMap<Mark, Option<Arc<str>>>;

/// The most texts kept of a note that nobody accepts. They only show who wrote what: the note has
/// every line.
const MOST_ORIGINALS: usize = 10;
/// The most pairs of lines to compare, which takes about 4 ms: more would block the window.
const MOST_PAIRS: usize = 1_000_000;

/// When and where something was written; the later wins. What is written after seeing something
/// always has a later time, so it isn't always the one of the clock.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mark {
    pub time: i64,
    pub computer: Computer,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marked {
    pub type_name: Name,
    /// `None` for an optional one that was cleared. The note isn't here.
    pub fields: BTreeMap<Name, (Option<Value>, Mark)>,
    pub note: Note,
    /// When each computer last changed the record.
    pub changed: Seen,
    /// What whoever deleted the record had seen: what they hadn't brings it back.
    pub deleted: Seen,
    /// The deletions that whoever made the record again knew: they need nobody to be told.
    pub restored: Seen,
}

/// The note of a concept or a project, which keeps every text that no later one has seen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    /// At most one for each computer, because its next one replaces it.
    pub versions: BTreeMap<Computer, Version>,
    /// Up to when the versions of each computer were replaced.
    pub replaced: Seen,
    /// The last time each computer accepted the note as it is, and what it had seen of it. They
    /// can't be added together: nobody may have seen two texts next to each other.
    pub accepted: BTreeMap<Computer, (i64, Seen)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub time: i64,
    pub text: Option<Arc<str>>,
    /// The texts written apart that it replaced, until someone accepts them.
    pub originals: Originals,
}

pub(super) fn is_note(type_name: &str, field: &str) -> bool {
    field == "note" && !type_name.contains('.')
}

fn covers(seen: &Seen, computer: &str, time: i64) -> bool {
    seen.get(computer).is_some_and(|seen| *seen >= time)
}

/// The last changes that whoever had seen this much didn't know.
pub(super) fn unseen<'a>(
    changed: &'a Seen,
    seen: &Seen,
) -> impl Iterator<Item = (i64, &'a Computer)> {
    let changed = changed.iter().map(|(computer, time)| (*time, computer));
    changed.filter(|(time, computer)| !covers(seen, computer, *time))
}

/// Keeps the later time of each computer.
pub(super) fn join_seen(seen: &mut Seen, other: impl IntoIterator<Item = (Computer, i64)>) {
    for (computer, time) in other {
        let known = seen.entry(computer).or_insert(time);
        *known = time.max(*known);
    }
}

impl Marked {
    pub(super) fn new(type_name: Name) -> Self {
        Self {
            type_name,
            fields: BTreeMap::new(),
            note: Note::default(),
            changed: Seen::new(),
            deleted: Seen::new(),
            restored: Seen::new(),
        }
    }

    /// The value of a field, even if it is a reference to something that isn't in the document.
    pub(super) fn value(&self, field: &str) -> Option<&Value> {
        self.fields.get(field)?.0.as_ref()
    }

    /// Takes the later of each value, so the order, the grouping, and the repetition of what
    /// arrives don't matter.
    pub fn join(&mut self, other: Self) {
        for (name, field) in other.fields {
            if self.fields.get(&name).is_none_or(|known| known.1 < field.1) {
                self.fields.insert(name, field);
            }
        }
        self.note.join(other.note);
        join_seen(&mut self.changed, other.changed);
        join_seen(&mut self.deleted, other.deleted);
        join_seen(&mut self.restored, other.restored);
    }

    /// What this computer wrote after this time, to send to the others; `None` if nothing.
    pub fn since(&self, computer: &Computer, time: i64) -> Option<Self> {
        let newer = |seen: &Seen| seen.get(computer).is_some_and(|last| *last > time);
        let mut new = Self::new(self.type_name.clone());
        let fields = self.fields.iter();
        let fields = fields.filter(|(_, (_, mark))| mark.computer == *computer && mark.time > time);
        new.fields = fields
            .map(|(name, field)| (name.clone(), field.clone()))
            .collect();
        if newer(&self.changed) {
            new.changed = [(computer.clone(), self.changed[computer])].into();
            new.restored = self.restored.clone();
        }
        if newer(&self.deleted) {
            new.deleted = self.deleted.clone();
        }
        let version = self.note.versions.get(computer).map(|it| it.time);
        let accepted = self.note.accepted.get(computer).map(|it| it.0);
        if version.max(accepted) > Some(time) {
            // Whole: without the others, it would say that what they replaced is gone.
            new.note = self.note.clone();
        }
        (new != Self::new(self.type_name.clone())).then_some(new)
    }

    /// Every time in it, with the computer it is of.
    pub fn times(&self) -> impl Iterator<Item = (&Computer, i64)> {
        let note = &self.note;
        let accepted = note.accepted.iter();
        let versions = note.versions.iter();
        let originals = note.versions.values().flat_map(|it| it.originals.keys());
        let marks = self.fields.values().map(|(_, mark)| mark);
        let marks = marks.chain(originals);
        let seen = [&self.changed, &self.deleted, &self.restored, &note.replaced];
        let seen = seen.into_iter().chain(accepted.clone().map(|it| &it.1.1));
        marks
            .map(|mark| (&mark.computer, mark.time))
            .chain(seen.flatten().map(|(computer, time)| (computer, *time)))
            .chain(accepted.map(|(computer, it)| (computer, it.0)))
            .chain(versions.map(|(computer, it)| (computer, it.time)))
    }

    /// The same with other marks, given for each one and for what was seen.
    pub(super) fn with(&self, mark: impl Fn(&Mark) -> Mark, seen: impl Fn(&Seen) -> Seen) -> Self {
        let at = |computer: &Computer, time| {
            let computer = computer.clone();
            mark(&Mark { time, computer })
        };
        let fields = self.fields.iter();
        let fields = fields.map(|(name, (value, it))| (name.clone(), (value.clone(), mark(it))));
        let versions = self.note.versions.iter().map(|(computer, version)| {
            let Mark { time, computer } = at(computer, version.time);
            let originals = version.originals.iter();
            let originals = originals.map(|(it, text)| (mark(it), text.clone()));
            let version = Version {
                time,
                text: version.text.clone(),
                originals: originals.collect(),
            };
            (computer, version)
        });
        let accepted = self.note.accepted.iter().map(|(computer, (time, had))| {
            let Mark { time, computer } = at(computer, *time);
            (computer, (time, seen(had)))
        });
        Self {
            type_name: self.type_name.clone(),
            fields: fields.collect(),
            note: Note {
                versions: versions.collect(),
                replaced: seen(&self.note.replaced),
                accepted: accepted.collect(),
            },
            changed: seen(&self.changed),
            deleted: seen(&self.deleted),
            restored: seen(&self.restored),
        }
    }
}

impl Note {
    fn join(&mut self, other: Self) {
        for (computer, version) in other.versions {
            let known = self.versions.get(&computer);
            if known.is_none_or(|known| known.time < version.time) {
                self.versions.insert(computer, version);
            }
        }
        for (computer, accepted) in other.accepted {
            let known = self.accepted.get(&computer);
            if known.is_none_or(|known| known.0 < accepted.0) {
                self.accepted.insert(computer, accepted);
            }
        }
        join_seen(&mut self.replaced, other.replaced);
        let replaced = &self.replaced;
        self.versions
            .retain(|computer, version| !covers(replaced, computer, version.time));
    }

    /// The text, and the latest of those it comes from while nobody has accepted them.
    pub(super) fn shown(&self) -> (Option<Arc<str>>, Originals) {
        let front = self.versions.iter().map(|(computer, version)| {
            let (time, computer) = (version.time, computer.clone());
            (Mark { time, computer }, version.text.clone())
        });
        let front: Originals = front.collect();
        let written = |text: &Option<Arc<str>>| text.clone().unwrap_or_default();
        let mut texts = front
            .values()
            .rev()
            .map(written)
            .filter(|it| !it.is_empty());
        // Without any, `None` and an empty text stay as the last one wrote them.
        let first = texts.next().map(Some);
        let first = first.unwrap_or_else(|| front.values().next_back().cloned().flatten());
        let text = texts.fold(first, |text, older| {
            Some(both(&text.unwrap_or_default(), &older).into())
        });

        let mut apart: Vec<&Originals> = self.versions.values().map(|it| &it.originals).collect();
        if front.values().map(written).collect::<BTreeSet<_>>().len() > 1 {
            apart.push(&front);
        }
        let accepted = |texts: &Originals| {
            let mut accepted = self.accepted.values();
            accepted.any(|(_, seen)| texts.keys().all(|it| covers(seen, &it.computer, it.time)))
        };
        apart.retain(|texts| !accepted(texts));
        let originals = apart.into_iter().flatten();
        let originals = originals.map(|(mark, text)| (mark.clone(), text.clone()));
        let mut originals: Originals = originals.collect();
        while originals.len() > MOST_ORIGINALS {
            originals.pop_first();
        }
        // Those left can be accepted without the older ones: once saved they would go.
        if accepted(&originals) {
            originals.clear();
        }
        (text, originals)
    }

    /// Makes it show this, and says if it had to write something. Accepting isn't a version: one
    /// written elsewhere meanwhile would seem to be apart from it.
    pub(super) fn write(
        &mut self,
        text: Option<&Value>,
        originals: &Originals,
        mark: &Mark,
    ) -> bool {
        let text = match text {
            Some(Value::Text(text)) => Some(text.clone()),
            _ => None,
        };
        let wanted = (text, originals.clone());
        let mut shown = self.shown();
        let mut seen = self.replaced.clone();
        let versions = self.versions.iter();
        join_seen(
            &mut seen,
            versions.map(|(computer, it)| (computer.clone(), it.time)),
        );
        let mut written = false;
        if shown.1 != wanted.1 {
            // Undoing it takes back what this computer had accepted.
            let accepted = if originals.is_empty() {
                seen.clone()
            } else {
                Seen::new()
            };
            self.accepted
                .insert(mark.computer.clone(), (mark.time, accepted));
            shown = self.shown();
            written = true;
        }
        if shown != wanted {
            let (text, originals) = wanted;
            let time = mark.time;
            let version = Version {
                time,
                text,
                originals,
            };
            self.replaced = seen;
            self.versions = [(mark.computer.clone(), version)].into();
            written = true;
        }
        written
    }
}

/// The lines of both texts, those in common once unless too many differ. Where they differ, the
/// newer ones come first.
fn both(newer: &str, older: &str) -> String {
    let (newer, older): (Vec<_>, Vec<_>) =
        (newer.split('\n').collect(), older.split('\n').collect());
    let same = |(a, b): &(&&str, &&str)| a == b;
    let start = iter::zip(&newer, &older).take_while(same).count();
    let (a, b) = (&newer[start..], &older[start..]);
    let end = iter::zip(a.iter().rev(), b.iter().rev())
        .take_while(same)
        .count();
    let (a, b) = (&a[..a.len() - end], &b[..b.len() - end]);

    let mut lines = newer[..start].to_vec();
    let (mut i, mut j) = (0, 0);
    if a.len() * b.len() <= MOST_PAIRS {
        // How many lines are in common from each pair of lines on.
        let width = b.len() + 1;
        let mut common = vec![0_u32; (a.len() + 1) * width];
        for (i, line) in a.iter().enumerate().rev() {
            for (j, other) in b.iter().enumerate().rev() {
                let at = i * width + j;
                common[at] = if line == other {
                    common[at + width + 1] + 1
                } else {
                    common[at + width].max(common[at + 1])
                };
            }
        }
        while i < a.len() && j < b.len() {
            let at = i * width + j;
            if a[i] != b[j] && common[at + width] < common[at + 1] {
                lines.push(b[j]);
                j += 1;
            } else {
                lines.push(a[i]);
                j += usize::from(a[i] == b[j]);
                i += 1;
            }
        }
    }
    lines.extend(&a[i..]);
    lines.extend(&b[j..]);
    lines.extend(&newer[newer.len() - end..]);
    lines.join("\n")
}
