//! Which concepts of the graph stand out, and which are hidden, by the projects they are in.

use nesso_core::Id;
use serde_json::{Value as Json, json};

/// What a row of the filter is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// The projects of a group, or those without one.
    Group(Option<Id>),
    /// The concepts of a project, or those in none.
    Project(Option<Id>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Included,
    Hidden,
}

/// Each part once, in the order they were chosen, so the colors already given don't change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter(Vec<(Part, Mark)>);

/// The projects as the Explorer lists them, and the concepts each has.
#[derive(Default)]
pub struct Places {
    pub groups: Vec<(Id, String)>,
    pub projects: Vec<Place>,
    /// How many concepts there are, also in no project. A concept is its index.
    pub concepts: usize,
}

pub struct Place {
    pub id: Id,
    pub name: String,
    pub group: Option<Id>,
    pub concepts: Vec<usize>,
}

impl Part {
    /// `place` is None for the concepts in no project.
    pub fn has(&self, place: Option<&Place>) -> bool {
        match self {
            Self::Group(group) => place.is_some_and(|place| place.group == *group),
            Self::Project(id) => place.map(|place| &place.id) == id.as_ref(),
        }
    }
}

impl Places {
    /// Whether each concept is in one of the places wanted.
    pub fn pick(&self, wanted: impl Fn(Option<&Place>) -> bool) -> Vec<bool> {
        let mut picked = vec![wanted(None); self.concepts];
        for i in self.projects.iter().flat_map(|place| &place.concepts) {
            picked[*i] = false;
        }
        for place in self.projects.iter().filter(|place| wanted(Some(place))) {
            for i in &place.concepts {
                picked[*i] = true;
            }
        }
        picked
    }

    /// The project that a part is about, if it is about one.
    fn find(&self, part: &Part) -> Option<&Place> {
        let Part::Project(Some(id)) = part else {
            return None;
        };
        self.projects.iter().find(|place| place.id == *id)
    }

    pub fn in_none(&self) -> Vec<bool> {
        self.pick(|place| place.is_none())
    }
}

impl Filter {
    pub fn only(project: Id) -> Self {
        Self(vec![(Part::Project(Some(project)), Mark::Included)])
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn mark(&self, part: &Part) -> Option<Mark> {
        let mut marks = self.0.iter();
        marks.find(|(it, _)| it == part).map(|(_, mark)| *mark)
    }

    /// Marks it, or no longer if it was marked like this.
    pub fn toggle(&mut self, part: Part, mark: Mark) {
        let before = self.mark(&part);
        self.0.retain(|(it, _)| *it != part);
        if before != Some(mark) {
            self.0.push((part, mark));
        }
    }

    /// Forgets the projects and groups that don't exist.
    pub fn prune(&mut self, places: &Places) {
        self.0.retain(|(part, _)| match part {
            Part::Group(Some(id)) => places.groups.iter().any(|(group, _)| group == id),
            Part::Project(Some(_)) => places.find(part).is_some(),
            _ => true,
        });
    }

    fn marks(&self, place: Option<&Place>, mark: Mark) -> bool {
        let mut marks = self.0.iter();
        marks.any(|(part, it)| *it == mark && part.has(place))
    }

    pub fn hides(&self, place: Option<&Place>) -> bool {
        self.marks(place, Mark::Hidden)
    }

    /// Whether its row looks hidden, as does that of a project whose group is.
    pub fn is_hidden(&self, places: &Places, part: &Part) -> bool {
        match part {
            Part::Group(_) => self.mark(part) == Some(Mark::Hidden),
            Part::Project(_) => self.hides(places.find(part)),
        }
    }

    fn matches(&self, place: Option<&Place>) -> bool {
        let includes = self.0.iter().any(|(_, mark)| *mark == Mark::Included);
        !self.hides(place) && (!includes || self.marks(place, Mark::Included))
    }

    pub fn matching(&self, places: &Places) -> Vec<bool> {
        places.pick(|place| self.matches(place))
    }

    /// Those with a place that isn't hidden.
    pub fn visible(&self, places: &Places) -> Vec<bool> {
        places.pick(|place| !self.hides(place))
    }

    /// Those that don't fade: of the part under the pointer, unless it is hidden, or that match.
    pub fn in_focus(&self, places: &Places, pointed: Option<&Part>) -> Vec<bool> {
        match pointed.filter(|part| !self.is_hidden(places, part)) {
            Some(part) => places.pick(|place| part.has(place)),
            None => self.matching(places),
        }
    }

    /// The projects to outline, with the number of the color of each, out of `colors`.
    pub fn outlines<'a>(&self, places: &'a Places, colors: usize) -> Vec<(&'a Place, usize)> {
        let included = self.0.iter().filter(|(_, mark)| *mark == Mark::Included);
        let projects = included.filter_map(|(part, _)| places.find(part));
        let mut used: Vec<usize> = Vec::new();
        let outlines = projects.filter(|place| !self.hides(Some(place)));
        let outlines = outlines.map(|place| {
            let first = hash(&place.id) as usize % colors;
            let others = (0..colors).map(|step| (first + step) % colors);
            let free = others.filter(|color| !used.contains(color));
            // Every other color, while there are any: two in a row are hard to tell apart.
            let parity = used.first().unwrap_or(&first) % 2;
            let color = free
                .min_by_key(|color| color % 2 != parity)
                .unwrap_or(first);
            used.push(color);
            (place, color)
        });
        outlines.collect()
    }

    /// How many projects are included and how many are hidden, also with their group.
    pub fn count(&self, places: &Places) -> (usize, usize) {
        let projects = || places.projects.iter().map(Some);
        let hidden = projects().filter(|it| self.hides(*it)).count();
        let shown = projects().filter(|it| !self.hides(*it));
        let included = shown.filter(|it| self.marks(*it, Mark::Included));
        (included.count(), hidden)
    }

    pub fn to_json(&self) -> Json {
        let marks = self.0.iter().map(|(part, mark)| {
            let (kind, id) = match part {
                Part::Group(id) => ("group", id),
                Part::Project(id) => ("project", id),
            };
            json!({ kind: id.as_deref(), "hidden": *mark == Mark::Hidden })
        });
        marks.collect()
    }

    /// Without what can't be read.
    pub fn from_json(json: &Json) -> Self {
        let read = |it: &Json| {
            let id = |kind| read_id(it.get(kind)?);
            let part = id("group").map(Part::Group);
            let part = part.or_else(|| id("project").map(Part::Project))?;
            let hidden = it["hidden"].as_bool()?;
            Some((part, if hidden { Mark::Hidden } else { Mark::Included }))
        };
        Self(
            json.as_array()
                .into_iter()
                .flatten()
                .filter_map(read)
                .collect(),
        )
    }
}

/// An id, or null.
pub fn read_id(json: &Json) -> Option<Option<Id>> {
    match json {
        Json::Null => Some(None),
        json => json.as_str().map(|id| Some(id.into())),
    }
}

/// That of the previous Nesso, so a project keeps its color.
fn hash(id: &str) -> u32 {
    let mut value = id.chars().fold(0, |value: u32, letter| {
        (value ^ letter as u32).wrapping_mul(0x0100_0193)
    });
    value = (value ^ value >> 16).wrapping_mul(0x85eb_ca6b);
    value = (value ^ value >> 13).wrapping_mul(0xc2b2_ae35);
    value ^ value >> 16
}

#[cfg(test)]
mod tests {
    use super::*;
    use Mark::{Hidden, Included};

    /// Six concepts: 0 in "a", 1 in "a" and "b", 2 in "b", 3 in "c", 4 in all, and 5 in none. "a"
    /// and "b" are in the group "g".
    fn places() -> Places {
        let place = |id: &str, group: Option<&str>, concepts: &[usize]| Place {
            id: id.into(),
            name: id.to_uppercase(),
            group: group.map(Id::from),
            concepts: concepts.into(),
        };
        Places {
            groups: vec![("g".into(), "G".into())],
            projects: vec![
                place("a", Some("g"), &[0, 1, 4]),
                place("b", Some("g"), &[1, 2, 4]),
                place("c", None, &[3, 4]),
            ],
            concepts: 6,
        }
    }

    fn project(id: &str) -> Part {
        Part::Project(Some(id.into()))
    }

    fn group() -> Part {
        Part::Group(Some("g".into()))
    }

    fn filter(marks: &[(Part, Mark)]) -> Filter {
        let mut filter = Filter::default();
        for (part, mark) in marks {
            filter.toggle(part.clone(), *mark);
        }
        filter
    }

    fn numbers(picked: &[bool]) -> Vec<usize> {
        (0..picked.len()).filter(|i| picked[*i]).collect()
    }

    #[test]
    fn a_filter_picks_concepts() {
        let none = Part::Project(None);
        let ungrouped = Part::Group(None);
        type Case<'a> = (&'a [(Part, Mark)], &'a [usize], &'a [usize]);
        let cases: [Case; 9] = [
            (&[], &[0, 1, 2, 3, 4, 5], &[0, 1, 2, 3, 4, 5]),
            (&[(project("a"), Included)], &[0, 1, 4], &[0, 1, 2, 3, 4, 5]),
            (
                &[(project("a"), Included), (project("c"), Included)],
                &[0, 1, 3, 4],
                &[0, 1, 2, 3, 4, 5],
            ),
            // Hidden only if every project of theirs is.
            (
                &[(project("a"), Hidden)],
                &[1, 2, 3, 4, 5],
                &[1, 2, 3, 4, 5],
            ),
            (&[(group(), Hidden)], &[3, 4, 5], &[3, 4, 5]),
            (
                &[(group(), Included), (project("a"), Hidden)],
                &[1, 2, 4],
                &[1, 2, 3, 4, 5],
            ),
            // Hiding a group wins over including one of its projects.
            (
                &[(group(), Hidden), (project("a"), Included)],
                &[],
                &[3, 4, 5],
            ),
            (&[(none.clone(), Included)], &[5], &[0, 1, 2, 3, 4, 5]),
            (
                &[(none, Hidden), (ungrouped, Included)],
                &[3, 4],
                &[0, 1, 2, 3, 4],
            ),
        ];
        for (marks, matching, visible) in cases {
            let filter = filter(marks);
            assert_eq!(numbers(&filter.matching(&places())), matching, "{marks:?}");
            assert_eq!(numbers(&filter.visible(&places())), visible, "{marks:?}");
        }
    }

    #[test]
    fn the_same_mark_twice_is_none_and_another_replaces_it() {
        let mut filter = filter(&[(project("a"), Included)]);
        filter.toggle(project("a"), Hidden);
        assert_eq!(filter.mark(&project("a")), Some(Hidden));
        filter.toggle(project("a"), Hidden);
        assert!(filter.is_empty());
    }

    #[test]
    fn what_is_pointed_at_is_in_focus_unless_it_is_hidden() {
        let places = places();
        let focus =
            |marks: &[(Part, Mark)], part| numbers(&filter(marks).in_focus(&places, Some(&part)));
        let included = (project("a"), Included);
        assert_eq!(focus(slice(&included), project("c")), [3, 4]);
        assert_eq!(focus(slice(&included), group()), [0, 1, 2, 4]);
        assert_eq!(focus(slice(&included), Part::Project(None)), [5]);
        let hidden = (project("b"), Hidden);
        assert_eq!(focus(slice(&hidden), project("b")), [0, 1, 3, 4, 5]);
        // Some of the group is still there.
        assert_eq!(focus(slice(&hidden), group()), [0, 1, 2, 4]);
        for part in [group(), project("b")] {
            assert_eq!(focus(&[(group(), Hidden)], part), [3, 4, 5]);
        }
    }

    fn slice(mark: &(Part, Mark)) -> &[(Part, Mark)] {
        std::slice::from_ref(mark)
    }

    #[test]
    fn each_included_project_has_a_color_of_its_own() {
        let outlines = |marks: &[(Part, Mark)]| {
            let (filter, places) = (filter(marks), places());
            let outlines = filter.outlines(&places, 8);
            let outlines = outlines
                .iter()
                .map(|(place, color)| (place.name.clone(), *color));
            outlines.collect::<Vec<_>>()
        };
        // As in the previous Nesso.
        let all = ["c", "a", "b"].map(|id| (project(id), Included));
        let found = outlines(&all);
        assert_eq!(found, [("C".into(), 2), ("A".into(), 4), ("B".into(), 6)]);
        assert_eq!(outlines(&all[..2]), found[..2]);

        assert!(outlines(&[(group(), Included)]).is_empty());
        let mut hidden = all.to_vec();
        hidden.push((group(), Hidden));
        assert_eq!(outlines(&hidden), found[..1]);
    }

    #[test]
    fn it_counts_the_projects_of_a_group() {
        let marks = [(group(), Included), (project("a"), Hidden)];
        assert_eq!(filter(&marks).count(&places()), (1, 1));
        let none = [(Part::Project(None), Included)];
        assert_eq!(filter(&none).count(&places()), (0, 0));
    }

    #[test]
    fn it_comes_back_without_what_is_gone_or_cannot_be_read() {
        let kept = filter(&[
            (project("a"), Included),
            (group(), Hidden),
            (Part::Group(None), Included),
            (Part::Project(None), Hidden),
        ]);
        let mut json = kept.to_json();
        assert_eq!(Filter::from_json(&json), kept);
        let more = [
            json!({ "project": "gone", "hidden": false }),
            json!({ "group": "gone", "hidden": true }),
            json!({ "project": 1, "hidden": true }),
            json!({ "project": "a" }),
            json!("a"),
        ];
        json.as_array_mut().unwrap().extend(more);
        let mut read = Filter::from_json(&json);
        read.prune(&places());
        assert_eq!(read, kept);
        assert!(Filter::from_json(&json!("wide")).is_empty());
    }
}
