//! Finding projects and concepts by name, to open one, to add the selected concept to a project, or
//! to connect it to another.

use crate::{
    connections,
    details::{self, linked},
    explorer::{group_name, name},
    import,
    window::Nesso,
};
use nesso_core::Record;
use nesso_host::{name_limit, ordered};
use nesso_ui::components::search::{self, ComboboxState, Fold, ResultGroup, SearchResult};
use nesso_ui::{Theme, icons, t};
use rune::{El, Icon, Tx};
use serde_json::json;
use std::{cmp::Reverse, collections::BTreeSet, sync::Arc};

/// The keys of the buttons that open it.
pub const KEY: &str = "open-search";
pub const ADD: &str = "add-to-project";
/// Before the name of a concept to create, in the id of its result.
const NEW: &str = "new:";
/// How many results of a kind are shown.
const SHOWN: usize = 8;

#[derive(Default)]
pub struct Search {
    pub list: ComboboxState,
    purpose: Purpose,
}

/// What happens to the result that is chosen.
#[derive(Default)]
enum Purpose {
    #[default]
    Open,
    /// The selected concept is added to it.
    AddToProject,
    /// The selected concept is connected to it.
    Connect,
}

pub fn open(nesso: &mut Nesso) {
    open_for(nesso, Purpose::Open);
}

pub fn add_to_project(nesso: &mut Nesso) {
    open_for(nesso, Purpose::AddToProject);
}

/// Only for a concept of the open project.
pub fn connect_to(nesso: &mut Nesso) {
    if nesso.explorer.open.is_some() && nesso.details.concept().is_some() {
        open_for(nesso, Purpose::Connect);
    }
}

fn open_for(nesso: &mut Nesso, purpose: Purpose) {
    nesso.search.purpose = purpose;
    search::open(&mut nesso.search.list);
}

pub fn view(nesso: &Nesso, theme: &'static Theme, overlays: &mut Vec<El>) {
    let Search { list, purpose } = &nesso.search;
    let (true, Some(document)) = (list.is_open(), nesso.document()) else {
        return;
    };
    let query = list.search().text.trim();
    let projects = |records| {
        let group = |project: &Record| group_name(document, project).into();
        found(t!("projects"), &icons::WORKFLOW, query, records, group)
    };
    let places = |concept: &Record| {
        let projects = linked(document, "concept", Some(&concept.id), "project");
        let names: Vec<_> = projects.iter().map(|project| name(project)).collect();
        if names.is_empty() {
            t!("no-project").into()
        } else {
            names.join(", ")
        }
    };
    let every = nesso.explorer.projects().cloned();
    let (label, focus_return, groups) = match purpose {
        Purpose::Open => {
            let mut groups = vec![projects(every.collect())];
            if !query.is_empty() {
                let concepts = ordered(document, "concept");
                groups.push(found(
                    t!("concepts"),
                    &icons::CIRCLE,
                    query,
                    concepts,
                    places,
                ));
            }
            if !query.is_empty() && score(t!("import.name"), query) > 0 {
                let id = import::KEY.into();
                let name = t!("import.name").into();
                groups.push(command(t!("search.commands"), id, &icons::DOWNLOAD, name));
            }
            (t!("search"), KEY, groups)
        }
        Purpose::AddToProject => {
            let mut others: Vec<_> = every.collect();
            for (project, _) in &nesso.details.projects {
                others.retain(|other| other != project);
            }
            (t!("add-to-project"), ADD, vec![projects(others)])
        }
        Purpose::Connect => {
            let mut here = nesso.details.concepts.clone();
            let ids: BTreeSet<_> = here.iter().map(|concept| concept.id.clone()).collect();
            here.retain(|concept| Some(&**concept) != nesso.details.concept());
            let mut others = ordered(document, "concept");
            others.retain(|concept| !ids.contains(&concept.id));
            let nowhere = |_: &Record| String::new();
            let mut groups = vec![
                found(
                    t!("search.in-this-project"),
                    &icons::CIRCLE,
                    query,
                    here,
                    nowhere,
                ),
                found(
                    t!("not-in-this-project"),
                    &icons::CIRCLE,
                    query,
                    others,
                    places,
                ),
            ];
            if !query.is_empty() {
                let (id, name) = (format!("{NEW}{query}"), t!("create-name", name = query));
                groups.push(command(t!("new-concept"), id, &icons::PLUS, name));
            }
            (t!("connect-to"), details::MENU, groups)
        }
    };
    let content = search::Search {
        key: "search",
        label,
        empty: t!("search.no-results"),
        groups,
        limit: match purpose {
            Purpose::Connect => name_limit("concept"),
            _ => usize::MAX,
        },
        focus_return,
    };
    search::search(theme, list, state, content, choose, overlays);
}

fn state(nesso: &mut Nesso) -> &mut ComboboxState {
    &mut nesso.search.list
}

/// A result that isn't a record, under a title of its own.
fn command(title: &str, id: String, icon: &'static Icon, name: String) -> ResultGroup {
    ResultGroup {
        title: title.into(),
        results: vec![SearchResult {
            id,
            icon,
            name,
            detail: String::new(),
        }],
    }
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
    let is_project = nesso.explorer.projects().any(|project| *project.id == *id);
    match nesso.search.purpose {
        Purpose::Open if is_project => details::go(nesso, Some(id.into()), None),
        Purpose::Open => {
            open_concept(nesso, id);
            nesso.details.pane.set_open(true);
        }
        Purpose::AddToProject => {
            let concept = nesso.details.concept().map(|concept| &*concept.id);
            let params = json!({ "project": id, "concept": concept });
            nesso.run("project.add-concept", params);
        }
        Purpose::Connect => connections::connect(nesso, id.strip_prefix(NEW).ok_or(id), tx),
    }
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
