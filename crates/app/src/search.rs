//! Finding projects and concepts by name, to open one or to add the selected concept to a project.

use crate::{
    details::{self, linked},
    explorer::{group_name, name},
    import,
    window::Nesso,
};
use nesso_core::Record;
use nesso_host::ordered;
use nesso_ui::components::search::{self, ComboboxState, Fold, ResultGroup, SearchResult};
use nesso_ui::{Theme, icons};
use rune::{El, Icon, Tx};
use serde_json::json;
use std::{cmp::Reverse, sync::Arc};

/// The keys of the buttons that open it.
pub const KEY: &str = "open-search";
pub const ADD: &str = "add-to-project";
/// How many results of a kind are shown.
const SHOWN: usize = 8;

#[derive(Default)]
pub struct Search {
    pub list: ComboboxState,
    /// Whether the choice is a project for the selected concept.
    adding: bool,
}

pub fn open(nesso: &mut Nesso) {
    nesso.search.adding = false;
    search::open(&mut nesso.search.list);
}

pub fn add_to_project(nesso: &mut Nesso) {
    nesso.search.adding = true;
    search::open(&mut nesso.search.list);
}

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let Search { list, adding } = &nesso.search;
    let (true, Some(document)) = (list.is_open(), nesso.document()) else {
        return;
    };
    let query = list.search().text.trim();
    let mut projects: Vec<_> = nesso.explorer.projects().cloned().collect();
    if *adding {
        projects.retain(|project| !nesso.details.projects.contains(project));
    }
    let group = |project: &Record| group_name(document, project).into();
    let mut groups = vec![found("Projects", &icons::WORKFLOW, query, projects, group)];
    if !adding && !query.is_empty() {
        let places = |concept: &Record| {
            let projects = linked(document, "concept", Some(&concept.id), "project");
            let names: Vec<_> = projects.iter().map(|project| name(project)).collect();
            if names.is_empty() {
                "No project".into()
            } else {
                names.join(", ")
            }
        };
        let concepts = ordered(document, "concept");
        groups.push(found("Concepts", &icons::CIRCLE, query, concepts, places));
    }
    if !adding && !query.is_empty() && score(import::NAME, query) > 0 {
        let result = SearchResult {
            id: import::KEY.into(),
            icon: &icons::DOWNLOAD,
            name: import::NAME.into(),
            detail: String::new(),
        };
        groups.push(ResultGroup {
            title: "Commands".into(),
            results: vec![result],
        });
    }
    let (label, focus_return) = if *adding {
        ("Add to project", ADD)
    } else {
        ("Search", KEY)
    };
    let content = search::Search {
        key: "search",
        label,
        empty: "No results",
        groups,
        focus_return,
    };
    search::search(theme, list, state, content, choose, overlays);
}

fn state(nesso: &mut Nesso) -> &mut ComboboxState {
    &mut nesso.search.list
}

/// The records whose names match best, which among equals stay in the order given.
fn found(
    title: &str,
    icon: &'static Icon,
    query: &str,
    mut records: Vec<Arc<Record>>,
    detail: impl Fn(&Record) -> String,
) -> ResultGroup {
    records.retain(|record| score(name(record), query) > 0);
    records.sort_by_cached_key(|record| Reverse(score(name(record), query)));
    let results = records.iter().take(SHOWN).map(|record| SearchResult {
        id: record.id.to_string(),
        icon,
        name: name(record).into(),
        detail: detail(record),
    });
    ResultGroup {
        title: title.into(),
        results: results.collect(),
    }
}

/// How well a name matches: whole, from its start, somewhere, or with every word in any order.
/// 0 if it doesn't.
fn score(name: &str, query: &str) -> u8 {
    let fold = Fold::default();
    match fold.find(name, query).first() {
        Some(found) if *found == (0..name.len()) => 4,
        Some(found) if found.start == 0 => 3,
        Some(_) => 2,
        None => query
            .split_whitespace()
            .all(|word| fold.contains(name, word)) as u8,
    }
}

fn choose(nesso: &mut Nesso, id: &str, tx: &mut Tx) {
    if id == import::KEY {
        import::open(nesso, tx);
        return;
    }
    if nesso.search.adding {
        let params = json!({ "project": id, "concept": nesso.details.selected });
        nesso.run("project.add-concept", params);
        return;
    }
    if nesso.explorer.projects().any(|project| *project.id == *id) {
        details::go(nesso, Some(id.into()), None);
        return;
    }
    open_concept(nesso, id);
}

/// Opens it in the open project if it is there, otherwise in the first of its projects. In the
/// graph, if it is in none.
pub fn open_concept(nesso: &mut Nesso, id: &str) {
    let Some(document) = nesso.document() else {
        return;
    };
    let projects = linked(document, "concept", Some(id), "project");
    let open = nesso.explorer.open.as_deref();
    let here = projects.iter().find(|project| Some(&*project.id) == open);
    let project = here.or(projects.first());
    let project = project.map(|project| project.id.to_string());
    details::go(nesso, project, Some(id.into()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closer_names_score_higher() {
        for (name, query, expected) in [
            ("Memory", "memory", 4),
            ("Mémoire", "mem", 3),
            ("Working memory", "mem", 2),
            ("Working memory", "memory work", 1),
            ("Working memory", "memory loss", 0),
            ("Memoire", "mém", 0),
            ("Memory", "", 1),
        ] {
            assert_eq!(score(name, query), expected, "{name:?} for {query:?}");
        }
    }
}
