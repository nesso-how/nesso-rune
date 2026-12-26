//! The window in states worth a look, on made-up documents in temporary folders.

mod readme;

use crate::backups::Shown;
use crate::filter::{Mark, Part};
use crate::import::{self, Phase as ImportPhase};
use crate::messages::{self, About, Done, Question, explain};
use crate::search;
use crate::window::{Nesso, Phase, Restored, Start, load, now};
use crate::zoom::Zoom;
use crate::{agents, clipboard, commands, connections, details, plugins, settings};
use nesso_core::Types;
use nesso_host::{
    Agreed, Error, ErrorCode, Sources,
    cli::Candidate,
    import::read,
    ordered, records,
    storage::{Linked, Status, Storage, Trouble},
};
use rune::{PointerPress, TextEdit};
use rune_update::machine::View;
use serde_json::{Value as Json, json};
use std::{
    env, fs, mem,
    path::{Path, PathBuf},
    process,
    rc::Rc,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type Scene = fn(&mut Nesso);

pub const SCENES: &[(&str, Scene)] = &[
    ("opening", |n| n.logo = Some(f64::INFINITY)),
    ("first-launch", |n| {
        empty(n);
    }),
    ("explorer", |n| {
        sample(n);
    }),
    ("explorer-narrow", |n| {
        sample(n);
        n.sidebar.set_width(200.0);
    }),
    ("project-empty", |n| {
        sample(n);
        let project = create(n, "project", json!({ "name": "Biology" }));
        details::go(n, Some(project), None);
    }),
    ("concept", concept),
    ("concept-narrow", |n| {
        concept(n);
        n.details.pane.set_width(200.0);
    }),
    ("note-strip", note_strip),
    ("note-strip-narrow", |n| {
        note_strip(n);
        n.sidebar.set_width(200.0);
        n.details.pane.set_width(200.0);
    }),
    ("concept-menu", |n| {
        concept(n);
        n.details.menu = Some(PointerPress { x: 1050.0, y: 28.0 });
    }),
    ("commands", |n| {
        sample(n);
        n.commands.menu = Some(PointerPress { x: 760.0, y: 28.0 });
    }),
    ("command", |n| {
        sample(n);
        let export =
            commands::requests(n, nesso_ui::theme(false)).find(|it| it.command.id == "export.json");
        n.commands.phase = commands::Phase::Asking(export.expect("it comes with the program"));
    }),
    ("command-failed", |n| {
        sample(n);
        n.run("import.json", json!({ "file": "{}" }));
    }),
    ("hidden-explorer", |n| hide(n, true, false)),
    ("hidden-details", |n| hide(n, false, true)),
    ("hidden-both", |n| hide(n, true, true)),
    ("connections", |n| {
        connected(n);
    }),
    ("connections-narrow", |n| {
        connected(n);
        n.details.pane.set_width(200.0);
    }),
    ("relation", relation),
    ("relation-types", |n| {
        relation(n);
        write_type(n);
    }),
    ("relation-narrow", |n| {
        relation(n);
        n.details.pane.set_width(200.0);
    }),
    ("limit", |n| {
        limit(n);
        n.handle
            .update(|n, tx| details::write_in(n, details::NAME, tx));
    }),
    ("limit-relation", limit_type),
    ("limit-relation-narrow", |n| {
        limit_type(n);
        n.details.pane.set_width(200.0);
    }),
    ("limit-map", |n| {
        limit(n);
        n.details.pane.set_open(false);
        n.handle.update(details::rename);
    }),
    ("limit-explorer", |n| {
        let id = sample(n);
        let name = "What helps to remember for a long time, and what we lose anyway";
        n.run("project.update", json!({ "id": id, "name": name }));
        n.handle.update(move |n, tx| n.explorer.rename(&id, tx));
    }),
    ("map", map),
    ("map-narrow", |n| {
        map(n);
        n.details.pane.set_width(200.0);
    }),
    ("map-boxes", boxes),
    ("map-cut", cut),
    ("map-concepts", |n| several(n, true, false)),
    ("map-concepts-narrow", |n| {
        several(n, true, false);
        n.details.pane.set_width(200.0);
    }),
    ("map-relations", |n| several(n, false, true)),
    ("map-relations-narrow", |n| {
        several(n, false, true);
        n.details.pane.set_width(200.0);
    }),
    ("map-both", |n| several(n, true, true)),
    ("map-colors", |n| colors(n, &[])),
    // One of each kind, and the color of the border itself.
    ("map-colors-selected", |n| {
        let selected = ["sand", "sky", "#fff6bf", "#1d2b53", "#ff3d00"];
        colors(n, &[&selected[..], &PRIMARY, &["All", ""]].concat());
    }),
    ("style", |n| colors(n, &["All"])),
    ("style-several", |n| colors(n, &["sand", "sky"])),
    ("style-mixed", |n| colors(n, &["Italic", "All"])),
    ("style-narrow", |n| {
        colors(n, &["Italic", "All"]);
        n.details.pane.set_width(200.0);
    }),
    ("components", components),
    ("components-narrow", |n| {
        components(n);
        n.sidebar.set_width(200.0);
        n.details.pane.set_width(200.0);
    }),
    ("review", review),
    ("readme", readme::readme),
    ("review-narrow", |n| {
        review(n);
        n.sidebar.set_width(200.0);
        n.details.pane.set_width(200.0);
    }),
    ("delete-several", |n| {
        several(n, true, false);
        details::ask_to_delete(n);
    }),
    ("delete-all", |n| {
        several(n, true, false);
        details::select_all(n);
        details::ask_to_delete(n);
    }),
    ("graph-empty", |n| {
        empty(n);
        create(n, "project", json!({ "name": "Memory" }));
    }),
    ("graph", |n| graph(n, 60)),
    ("graph-few", |n| graph(n, 4)),
    ("graph-many", |n| graph(n, 400)),
    ("graph-narrow", |n| {
        graph(n, 60);
        n.sidebar.set_width(200.0);
        n.details.pane.set_width(200.0);
    }),
    ("graph-selected", |n| {
        graph(n, 60);
        select(n, "Memory 0");
    }),
    ("graph-concepts", |n| {
        graph(n, 60);
        let concepts = n.details.concepts.iter().step_by(12);
        let concepts: Vec<_> = concepts.map(|it| it.id.to_string()).collect();
        details::select(n, concepts);
    }),
    ("graph-filter", |n| filter(n, None)),
    ("graph-filter-narrow", |n| {
        filter(n, None);
        n.sidebar.set_width(200.0);
        n.details.pane.set_width(200.0);
    }),
    ("graph-filter-selected", |n| filter(n, Some("Memory 0"))),
    ("graph-filter-pointed", |n| {
        filter(n, None);
        n.graph.pointed = Some(project(n, 2));
    }),
    ("delete-concept", |n| {
        concept(n);
        details::ask_to_delete(n);
    }),
    ("search", |n| {
        sample(n);
        search::open(n);
    }),
    ("search-results", |n| {
        sample(n);
        create(n, "concept", json!({ "name": "Mémoire" }));
        search::open(n);
        *n.search.list.search_mut() = TextEdit::new("mem");
    }),
    ("search-narrow", |n| {
        concept(n);
        n.sidebar.set_width(200.0);
        n.details.pane.set_width(200.0);
        search::add_to_project(n);
    }),
    ("connect", |n| {
        connected(n);
        search::connect_to(n);
        *n.search.list.search_mut() = TextEdit::new("in");
    }),
    ("import", |n| {
        let folder = empty(n);
        // The dialog itself reads it on another thread.
        let import = read(&backup(&folder)).expect("the backup is valid");
        n.import.phase = ImportPhase::Ready { file: None, import };
    }),
    ("import-failed", |n| {
        let folder = empty(n);
        let file = backup(&folder);
        fs::write(&file, "{}").expect("the backup can be replaced");
        let error = read(&file).expect_err("it isn't a backup any more");
        n.import.phase = ImportPhase::Failed(explain(&error, About::Backup));
    }),
    ("search-import", |n| {
        sample(n);
        search::open(n);
        *n.search.list.search_mut() = TextEdit::new("import");
    }),
    ("zoomed", |n| {
        sample(n);
        n.zoom = Zoom::new(4);
    }),
    ("imported", |n| {
        sample(n);
        details::go(n, None, None);
        n.done = Some(Done::held(import::done(2, 3), true));
    }),
    ("saved-image", |n| {
        concept(n);
        let mut done = Done::held(
            nesso_ui::t!("notice.saved", name = "Memory - Map.png"),
            false,
        );
        done.opens = Some("Memory - Map.png".into());
        n.done = Some(done);
    }),
    ("concept-alone", |n| {
        sample(n);
        let concept = create(n, "concept", json!({ "name": "Attention" }));
        details::go(n, None, Some(concept));
    }),
    ("menu", |n| {
        let project = sample(n);
        n.explorer.menu = Some((project, PointerPress { x: 140.0, y: 250.0 }));
        n.explorer.groups_open = true;
    }),
    ("delete-project", |n| {
        n.question = Some(Question::DeleteProject {
            id: sample(n),
            name: "Memory".into(),
            only_here: 2,
            keep: false,
        });
    }),
    ("delete-group", |n| {
        sample(n);
        let groups = n.document().map(|document| ordered(document, "group"));
        let id = groups.map(|groups| groups[0].id.to_string());
        n.question = Some(Question::DeleteGroup {
            id: id.expect("the sample is open"),
            name: "Psychology".into(),
        });
    }),
    ("problems", |n| {
        sample(n);
        n.problems.save = Some(full_disk());
        n.problems.backup = Some(full_disk());
        n.refused = Some("project.update: name must be text, not null".into());
    }),
    ("agent", |n| {
        concept(n);
        ask(n);
    }),
    ("agent-edit", |n| {
        concept(n);
        ask(n);
        n.agents.reads.insert("claude".into());
    }),
    ("folder", |n| {
        concept(n);
        let plan = plan(
            "/private/var/folders/x4/k2v9c7wq5b1m8r3t6y0d_z40000gn/T/agent/plugins/study-plan",
        );
        n.folders
            .requests
            .push((plan, agents::Phase::Asked(Vec::new())));
    }),
    ("agent-below", |n| {
        concept(n);
        n.problems.save = Some(full_disk());
        ask(n);
    }),
    ("unsaved", |n| {
        sample(n);
        let why = explain(&full_disk(), About::Document);
        n.question = Some(Question::Unsaved(why));
    }),
    ("not-open", |n| {
        let message = "The document is already open; close it there, or use that Nesso".into();
        let code = ErrorCode::InUse;
        let reason = None;
        n.phase = Phase::NotOpen((
            Error {
                code,
                message,
                reason,
            },
            None,
        ));
    }),
    // Its buttons work, on a real damaged document.
    ("damaged", |n| {
        damaged(n);
    }),
    ("damaged-without-backups", |n| {
        let folder = damaged(n);
        fs::remove_dir_all(folder.join("backups")).expect("the backups can be deleted");
        reload(n, &folder);
    }),
    ("settings", |n| {
        concept(n);
        n.settings.page = Some(0);
    }),
    // Review is off, and so has no tab nor section. The last two are in a folder, one of which is
    // gone.
    ("settings-plugins", |n| {
        concept(n);
        n.settings.choices.off.insert("review".into());
        let gone = "/home/ada/plugins/reading-list";
        let why = Error {
            code: ErrorCode::NoPluginFolder,
            message: String::new(),
            reason: Some(gone.into()),
        };
        let (plan, gone) = (plan("/home/ada/plugins/study-plan"), plan(gone));
        for (id, plugin, files) in [
            ("reading-list", gone, Err(why)),
            ("study-plan", plan.clone(), Ok(plan.files)),
        ] {
            let folders = &mut n.settings.choices.folders;
            folders.insert(id.into(), plugin.wants);
            n.folders.files.insert(id.into(), files);
        }
        n.enable_plugins(plugins::bundled());
        n.settings.page = Some(1);
    }),
    ("settings-about", |n| {
        concept(n);
        n.settings.page = Some(5);
    }),
    ("settings-update", |n| {
        concept(n);
        n.settings.page = Some(5);
        n.updates.view = View::Ready("0.2.0".into());
    }),
    ("news", |n| {
        concept(n);
        n.settings.page = Some(5);
        n.news.is_open = true;
    }),
    ("news-updated", |n| {
        concept(n);
        n.news.is_new = true;
    }),
    ("settings-agents", |n| {
        concept(n);
        // The last one is a mistake.
        let agents = json!({ "claude": "edit", "codex": "read", "Terminal": "read", "gpt": "all" });
        let settings = json!({ "agents": agents }).to_string();
        fs::write(n.data_folder().join("settings.json"), settings).expect("the folder is there");
        let refused = ("gemini".into(), agents::Phase::Refused);
        n.agents.requests.push(refused);
        agents_page(n);
    }),
    ("settings-agents-none", |n| {
        concept(n);
        agents_page(n);
    }),
    ("settings-backups", |n| {
        backups(n);
    }),
    ("settings-backups-none", |n| {
        concept(n);
        backups_page(n);
    }),
    ("settings-backups-away", |n| {
        let folder = backups(n);
        let away = json!({ "backups": "/Volumes/Archive/nesso-1f0c" });
        fs::write(folder.join("settings.json"), away.to_string()).expect("the folder is there");
        backups_page(n);
    }),
    ("settings-backups-full", |n| {
        backups(n);
        n.problems.backup = Some(full_disk());
    }),
    ("settings-sync-none", |n| {
        concept(n);
        n.settings.page = Some(settings::SYNC);
    }),
    ("settings-sync", sync_page),
    ("settings-sync-missing", |n| {
        sync_page(n);
        n.sync.status.trouble = Some(Trouble::FolderMissing);
    }),
    ("settings-sync-replace", |n| {
        concept(n);
        n.settings.page = Some(settings::SYNC);
        n.question = Some(Question::SyncReplace {
            path: "/Shared/Study notes".into(),
            names: vec!["MacBook Air".into()],
        });
    }),
    ("sync-returned", |n| {
        concept(n);
        crate::sync::example_returned(n, find(n, "Forgetting curve"));
    }),
    ("restore", |n| {
        let folder = backups(n);
        let mut all = nesso_host::storage::backups(&folder).expect("they can be read");
        n.question = Some(Question::Restore(all.pop().expect("there are some")));
    }),
    // With the data of two plugins that stays as it is.
    ("restored", |n| {
        let folder = backups(n);
        n.settings.page = None;
        let mut all = nesso_host::storage::backups(&folder).expect("they can be read");
        let restored = Restored {
            backup: all.pop().expect("there are some"),
            stay: ["maps.node", "maps.bend", "review.answer"]
                .map(Into::into)
                .into(),
            changed: true,
        };
        let mut done = messages::restored(n, &restored);
        done.can_undo = true;
        n.done = Some(done);
    }),
    ("settings-unreadable", |n| {
        concept(n);
        n.settings.page = Some(0);
        fs::write(n.data_folder().join("settings.json"), "{ theme").expect("the folder is there");
    }),
];

/// Shows the request of an agent, whose command has waited too long.
pub fn ask(nesso: &mut Nesso) {
    let request = ("claude".into(), agents::Phase::Asked(Vec::new()));
    nesso.agents.requests.push(request);
}

/// A plugin in this folder, which isn't there.
fn plan(folder: &str) -> Candidate {
    let package = json!({ "nesso": {
        "api": "0.1",
        "id": "study-plan",
        "label": "Study plan",
        "description": "What to study each day, up to an exam",
        "icon": "book-open",
    } });
    let these = |names: &[&str]| Types::These(names.iter().map(|&name| name.into()).collect());
    Candidate {
        id: "study-plan".into(),
        icon: Some("book-open"),
        wants: Agreed {
            folder: folder.into(),
            read: these(&["concept", "project", "relation"]),
            write: these(&["project"]),
        },
        files: Sources::single("").with("package.json", package.to_string()),
    }
}

/// What plugins can be made of, in a view and in a section.
fn components(nesso: &mut Nesso) {
    concept(nesso);
    let label = json!({ "label": "Components" });
    let section = json!({ "label": "Components", "for": "concept" });
    let package = json!({ "nesso": {
        "api": "0.1",
        "label": "Components",
        "id": "components",
        "read": ["concept", "project", "membership"],
        "views": { "all": label },
        "sections": { "all": section },
    } });
    let files = Sources::new()
        .with("package.json", package.to_string())
        .with("init.tsx", include_str!("scenes/components.tsx"));
    let Phase::Open(storage) = &mut nesso.phase else {
        panic!("the scene is open");
    };
    // The first by id is the one that is shown, so it comes before Maps.
    let plugins = Rc::get_mut(&mut nesso.plugins).expect("nothing is drawn yet");
    plugins.enable(files, storage).expect("the plugin is valid");
}

/// Selects a concept that is also in another project.
fn concept(nesso: &mut Nesso) {
    sample(nesso);
    select(nesso, "Forgetting curve");
}

/// Two copies of the same document, written separately and then brought together.
fn note_strip(nesso: &mut Nesso) {
    concept(nesso);
    let folder = nesso.scene.as_ref().expect("the scene has its own folder");
    let (other, shared) = (folder.join("other"), folder.join("shared"));
    for path in [&other, &shared] {
        fs::create_dir(path).expect("a new folder for the scene");
    }
    let id = find(nesso, "Forgetting curve");
    let Phase::Open(storage) = &mut nesso.phase else {
        panic!("the sample is open");
    };
    let copy = folder.with_extension("db");
    storage
        .save_copy(copy.clone())
        .recv()
        .expect("the writer answers")
        .expect("the sample is copied");
    fs::rename(copy, other.join("nesso.db")).expect("the copy becomes the other document");
    let mut other = Storage::open(&other, || 20, |_| {}).expect("the copy opens");
    let paragraph = "An easy test is to close the book and try to explain the main idea without looking. \
                     Come back to it after two days, then try it again without rereading the chapter.";
    let local = format!("Without review, memories fade.\n\n{paragraph}");
    let remote = format!(
        "Without review, memories fade.\n\n{}\n\nTry it with a friend.",
        paragraph
            .replace("two days", "three days")
            .replace("chapter.", "notes.")
    );
    let change = |storage: &mut Storage, note| {
        storage
            .run(
                "concept.update",
                json!({ "id": id, "note": note }),
                &nesso_host::person(),
            )
            .expect("the sample note can be edited");
    };
    change(storage, local);
    change(&mut other, remote);
    other.link(&shared, None).expect("the other copy links");
    other.watch(|_| {});
    other
        .close()
        .map_err(|(_, error)| error)
        .expect("the other copy sends its note");
    storage.link(&shared, None).expect("the local copy links");
    let (ready, arrived) = mpsc::channel();
    storage.watch(move |status| {
        if status.arrived {
            ready.send(()).ok();
        }
    });
    let until = Instant::now() + Duration::from_secs(5);
    while storage
        .document()
        .get(&id)
        .expect("the sample concept")
        .originals
        .is_empty()
    {
        arrived
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .expect("the sample notes arrive");
        while storage.receive().is_some() {}
    }
    nesso.show();
}

/// Selects a concept whose name can't have many more characters.
fn limit(nesso: &mut Nesso) {
    sample(nesso);
    let id = find(nesso, "Forgetting curve");
    let name = "The curve of what we forget in the days after a lesson";
    nesso.run("concept.update", json!({ "id": id, "name": name }));
    details::select(nesso, Some(id));
}

/// Writes the type of a relation, which can't have more characters.
fn limit_type(nesso: &mut Nesso) {
    let relation = connected(nesso);
    let kind = json!({ "id": relation, "type": "is slowed down for longer than" });
    nesso.run("relation.update", kind);
    details::select(nesso, Some(relation));
    write_type(nesso);
}

/// The cursor goes in the type of the relation, so its list opens.
fn write_type(nesso: &mut Nesso) {
    let write = |nesso: &mut Nesso, tx: &mut _| details::write_in(nesso, connections::TYPE, tx);
    nesso.handle.update(write);
}

/// The same without one of the panels, or both.
fn hide(nesso: &mut Nesso, explorer: bool, details: bool) {
    concept(nesso);
    nesso.sidebar.set_open(!explorer);
    nesso.details.pane.set_open(!details);
}

fn select(nesso: &mut Nesso, name: &str) {
    let concept = find(nesso, name);
    details::select(nesso, Some(concept));
}

/// The id of a concept of the open project.
fn find(nesso: &Nesso, name: &str) -> String {
    let mut concepts = nesso.details.concepts.iter();
    let concept = concepts.find(|concept| concept.text("name") == Some(name));
    concept.expect("the scene has it").id.to_string()
}

/// Connects that concept to others, one of them outside the project. Returns the first relation,
/// which is also in another project.
fn connected(nesso: &mut Nesso) -> String {
    concept(nesso);
    let outside = json!({ "name": "Savings method for syllables" });
    let outside = create(nesso, "concept", outside);
    // By name.
    let [curve, spaced, working] = [0, 1, 2].map(|i| nesso.details.concepts[i].id.to_string());
    let methods = &*nesso.details.projects[1].0.id;
    let shared = json!({ "project": methods, "concept": spaced });
    nesso.run("project.add-concept", shared);
    connect(nesso, &curve, &working, "");
    connect(nesso, &curve, &outside, "is measured in trials with");
    connect(nesso, &spaced, &curve, "slows down")
}

fn relation(nesso: &mut Nesso) {
    let relation = connected(nesso);
    details::select(nesso, Some(relation));
}

/// A map with what a relation can look like: on its own, in both directions, bent, and in an arrow
/// shared by those that leave or reach a concept. One is selected.
fn map(nesso: &mut Nesso) {
    empty(nesso);
    let project = create(nesso, "project", json!({ "name": "Memory" }));
    let mut concept = |name, x, y| place(nesso, &project, name, x, y);
    let memory = concept("Memory", 0, 0);
    let kinds = [
        ("Working memory", -90),
        ("Episodic memory", 0),
        ("Semantic memory", 90),
    ];
    let kinds = kinds.map(|(name, y)| concept(name, 260, y));
    let habits = [("Sleep", 160), ("Exercise", 250)].map(|(name, y)| concept(name, -280, y));
    let attention = concept("Attention", 0, 205);
    let load = concept("Cognitive load", 260, 205);
    for kind in &kinds {
        connect(nesso, &memory, kind, "includes");
    }
    for habit in &habits {
        connect(nesso, habit, &attention, "improves");
    }
    connect(nesso, &attention, &load, "limits");
    connect(nesso, &load, &attention, "tires");
    connect(nesso, &attention, &memory, "");
    let bent = connect(nesso, &habits[0], &memory, "strengthens");
    nesso.run(
        "maps.bend",
        json!({ "project": project, "relation": bent, "bend": -0.25 }),
    );
    details::go(nesso, Some(project), Some(bent));
}

/// A map with a box around three concepts. It has two arrows, one of which branches to another
/// concept. Two more are too far apart to have one.
fn boxes(nesso: &mut Nesso) {
    empty(nesso);
    let project = create(nesso, "project", json!({ "name": "Memory" }));
    let mut concept = |name, x, y| place(nesso, &project, name, x, y);
    let memory = concept("Memory", 0, 130);
    let kinds = [("Working memory", 40), ("Episodic memory", 100)];
    let kinds = kinds.map(|(name, y)| concept(name, 250, y));
    let [semantic, muscle] =
        [("Semantic memory", 160), ("Muscle memory", 240)].map(|(name, y)| concept(name, 250, y));
    let recall = concept("Recall", 0, -40);
    let habits = [("Sleep", 85), ("Exercise", 175)].map(|(name, y)| concept(name, -230, y));
    let near = [&kinds[0], &kinds[1], &semantic];
    for kind in near.into_iter().chain([&muscle]) {
        connect(nesso, &memory, kind, "includes");
    }
    for kind in near {
        connect(nesso, kind, &recall, "helps");
    }
    for habit in &habits {
        connect(nesso, habit, &memory, "improves");
    }
    details::go(nesso, Some(project), None);
}

/// Concepts that are due, new, and to review later, and one that isn't reviewed.
fn review(nesso: &mut Nesso) {
    map(nesso);
    let [memory, attention, sleep] = ["Memory", "Attention", "Sleep"].map(|name| find(nesso, name));
    let note =
        "Selects what gets into *working memory*.\n\n- it is limited\n- it improves with sleep";
    nesso.run("concept.update", json!({ "id": attention, "note": note }));
    let project = nesso.explorer.open.clone();
    create(
        nesso,
        "concept",
        json!({ "name": "Mnemonics", "project": project }),
    );
    let ratings = [
        (&memory, 30, 4),
        (&memory, 2, 3),
        (&attention, 20, 3),
        (&sleep, 3, 2),
    ];
    for (concept, days, rating) in ratings {
        let at = now() - days * 24 * 60 * 60_000;
        let rating = json!({ "concept": concept, "rating": rating, "at": at });
        nesso.run("review.rate", rating);
    }
    details::go(nesso, project, None);
    nesso.view = Some("review.views.review".into());
}

/// Half of its concepts cut, some of all with a color.
fn cut(nesso: &mut Nesso) {
    boxes(nesso);
    let document = nesso.document().expect("the scene is open");
    let memberships = records(document, "membership", None);
    for (membership, color) in memberships.iter().zip(["peach", "sky", "#1d2b53", "sage"]) {
        let style = json!({ "membership": *membership.id, "color": color });
        nesso.run("maps.style", style);
    }
    let half = nesso.details.concepts.iter().take(4);
    let half: Vec<_> = half.map(|it| it.id.to_string()).collect();
    details::select(nesso, half);
    nesso.handle.update(|nesso, tx| {
        clipboard::cut(nesso, tx);
        select(nesso, "Memory");
    });
}

/// The primary color of the light and of the dark theme.
const PRIMARY: [&str; 2] = ["#1a202b", "#e6e8ec"];

/// A map with every preset, other colors, and the styles, each on a concept named after it. It
/// comes from a backup.
fn colors(nesso: &mut Nesso, selected: &[&str]) {
    let folder = empty(nesso);
    let look = |name: &str| match name {
        "Bold makes a name wider" => json!({ "bold": true }),
        "Italic" => json!({ "italic": true }),
        "Strikethrough" => json!({ "strikethrough": true }),
        "All" => {
            json!({ "bold": true, "italic": true, "strikethrough": true, "color": "lavender" })
        }
        "" => json!({ "color": "rose" }),
        color => json!({ "color": color }),
    };
    let columns = [
        ["neutral", "sand", "peach", "rose", "sage"],
        ["mint", "sky", "lavender", "#fff6bf", "#1d2b53"],
        ["#ff3d00", "#00c853", "#808080", PRIMARY[0], PRIMARY[1]],
        [
            "Bold makes a name wider",
            "Italic",
            "Strikethrough",
            "All",
            "",
        ],
    ];
    let mut concepts = Vec::new();
    let mut members = Vec::new();
    for (x, column) in (0..).step_by(150).zip(columns) {
        for (y, name) in (0..).step_by(80).zip(column) {
            concepts.push(json!({ "@id": name, "rdfs:label": name }));
            let mut member = look(name);
            member["id"] = name.into();
            member["position"] = json!({ "x": x, "y": y });
            members.push(member);
        }
    }
    let map = json!({ "id": "colors", "name": "Colors", "members": members });
    let file = write_backup(&folder, json!(concepts), json!([map]));
    let import = read(&file).expect("the backup is valid");
    nesso.change(|storage, person| storage.import(import, person).map(|()| Json::Null));
    let project = nesso
        .document()
        .map(|document| ordered(document, "project"));
    let project = project.map(|projects| projects[0].id.to_string());
    details::go(nesso, project, None);
    let concepts = nesso.details.concepts.iter();
    let selected = concepts.filter(|it| selected.contains(&it.text("name").unwrap_or_default()));
    let selected: Vec<_> = selected.map(|it| it.id.to_string()).collect();
    details::select(nesso, selected);
}

/// The same map with some concepts selected, two of which are in another project, or the relations
/// of one type, or both.
fn several(nesso: &mut Nesso, concepts: bool, relations: bool) {
    map(nesso);
    let other = create(
        nesso,
        "project",
        json!({ "name": "Better sleep and memory" }),
    );
    let memory = find(nesso, "Memory");
    let mut selected = Vec::new();
    if concepts {
        selected.extend([memory.clone()]);
        selected.extend(["Sleep", "Attention", "Exercise"].map(|name| find(nesso, name)));
    }
    for concept in [&memory, &find(nesso, "Sleep")] {
        let shared = json!({ "project": other, "concept": concept });
        nesso.run("project.add-concept", shared);
    }
    if relations {
        let document = nesso.document().expect("the sample is open");
        let includes = records(document, "relation", Some(("source", &memory)));
        selected.extend(includes.iter().map(|relation| relation.id.to_string()));
    }
    details::select(nesso, selected);
}

/// Every concept, with none selected: some have more relations than others, some are in two
/// projects, and some in none.
fn graph(nesso: &mut Nesso, count: usize) {
    empty(nesso);
    let mut create = |what: &str, fields: Json| create(nesso, what, fields);
    let projects = ["Learning", "Health", "Work"];
    let projects = projects.map(|name| create("project", json!({ "name": name })));
    let concepts = (0..count).map(|i| {
        let name = ["Memory", "Sleep", "Habit", "Working method", "Energy"][i % 5];
        let project = projects.get(i * 4 / count);
        let fields = json!({ "name": format!("{name} {i}"), "project": project });
        create("concept", fields)
    });
    let concepts: Vec<_> = concepts.collect();
    for i in 1..count {
        // Mostly with one of the same project.
        let near = i / 4 + i % 3 * count / 40;
        let [source, target] = [&concepts[i], &concepts[near.min(i - 1)]];
        let kind = ["causes", "is part of", ""][i % 3];
        connect(nesso, source, target, kind);
    }
    for concept in concepts.iter().step_by(15) {
        let shared = json!({ "project": projects[2], "concept": concept });
        nesso.run("project.add-concept", shared);
    }
    details::go(nesso, None, None);
}

/// The graph with three projects included, of which many concepts are in several, and one hidden.
fn filter(nesso: &mut Nesso, selected: Option<&str>) {
    graph(nesso, 60);
    let group = |name| json!({ "name": name });
    let studies = create(nesso, "group", group("Studies"));
    create(nesso, "group", group("Archive"));
    let hidden = json!({ "name": "Research methods for the summer course" });
    let hidden = create(nesso, "project", hidden);
    let projects = nesso.graph.places.projects.iter();
    let projects: Vec<_> = projects.map(|place| place.id.to_string()).collect();
    for project in &projects[..2] {
        nesso.run("project.move", json!({ "id": project, "group": studies }));
    }
    let concepts = nesso.details.concepts.iter();
    let concepts: Vec<_> = concepts.map(|it| it.id.to_string()).collect();
    for (i, concept) in concepts.iter().enumerate() {
        let shared = [(3, &projects[0]), (4, &projects[1]), (5, &hidden)];
        for (_, project) in shared.iter().filter(|(every, _)| i % every == 0) {
            let shared = json!({ "project": project, "concept": concept });
            nesso.run("project.add-concept", shared);
        }
    }
    let marks = [Mark::Included, Mark::Included, Mark::Included, Mark::Hidden];
    for (i, mark) in marks.into_iter().enumerate() {
        let part = project(nesso, i);
        nesso.graph.filter.toggle(part, mark);
    }
    if let Some(name) = selected {
        select(nesso, name);
    }
}

/// In the order of the panel.
fn project(nesso: &Nesso, i: usize) -> Part {
    Part::Project(Some(nesso.graph.places.projects[i].id.clone()))
}

fn create(nesso: &mut Nesso, what: &str, fields: Json) -> String {
    create_with(nesso, &format!("{what}.create"), what, fields)
}

/// Counts the records of that type to choose the id, so a scene looks the same every time.
fn create_with(nesso: &mut Nesso, command: &str, what: &str, mut fields: Json) -> String {
    let document = nesso.document().expect("the sample is open");
    let count = records(document, what, None).len();
    // The first letter keeps apart the types, which can't share an id.
    let kind = what.as_bytes()[0];
    fields["id"] = format!("{kind:08x}-0000-4000-8000-{count:012}").into();
    let answer = nesso.run(command, fields);
    id(&answer.expect("the sample is valid"))
}

/// Creates a concept at this place on the map of a project.
fn place(nesso: &mut Nesso, project: &str, name: &str, x: i32, y: i32) -> String {
    let at = json!({ "project": project, "x": x, "y": y });
    let concept = create_with(nesso, "maps.create-concept", "concept", at);
    nesso.run("concept.update", json!({ "id": concept, "name": name }));
    concept
}

/// Returns the relation.
fn connect(nesso: &mut Nesso, source: &str, target: &str, kind: &str) -> String {
    let ends = json!({ "source": source, "target": target, "type": kind });
    create(nesso, "relation", ends)
}

fn id(answer: &Json) -> String {
    answer["id"].as_str().expect("it has an id").to_owned()
}

fn full_disk() -> Error {
    std::io::Error::other("database or disk is full").into()
}

/// Leaves a document that can't be read, with a backup of the sample. Returns its folder.
fn damaged(nesso: &mut Nesso) -> PathBuf {
    let folder = empty(nesso);
    create(nesso, "project", json!({ "name": "Memory" }));
    // The next opening backs it up.
    close(nesso);
    reload(nesso, &folder);
    close(nesso);
    fs::write(folder.join("nesso.db"), "damaged").expect("the document can be replaced");
    reload(nesso, &folder);
    folder
}

/// The page of the backups, with one from some days ago, yesterday, and today. Returns the folder.
fn backups(nesso: &mut Nesso) -> PathBuf {
    let folder = empty(nesso);
    close(nesso);
    // It has the date of the scenes.
    fs::remove_dir_all(folder.join("backups")).ok();
    for (ago, name) in [(3, "Memory"), (1, "Attention"), (0, "Sleep")] {
        let clock = move || now() - ago * 86_400_000;
        let storage = Storage::open(&folder, clock, |_| {}).expect("it was just closed");
        nesso.phase = Phase::Open(Box::new(storage));
        create(nesso, "project", json!({ "name": name }));
        // Closing waits for the backup.
        close(nesso);
    }
    reload(nesso, &folder);
    backups_page(nesso);
    folder
}

/// Read at once, or an image would come before it.
fn backups_page(nesso: &mut Nesso) {
    nesso.settings.page = Some(2);
    nesso.backups.shown = Some(Shown::read(&nesso.data_folder()));
}

/// The same.
fn agents_page(nesso: &mut Nesso) {
    nesso.settings.page = Some(4);
    nesso.agents.shown = Some(agents::Shown::read(&nesso.data_folder()));
}

fn sync_page(nesso: &mut Nesso) {
    concept(nesso);
    nesso.settings.page = Some(settings::SYNC);
    nesso.sync.status = Status {
        folder: "/Shared/Study notes".into(),
        checked: Some(now()),
        local_last: Some(now() - 600_000),
        computers: vec![Linked {
            id: "abcdef012345".into(),
            name: "MacBook Air".into(),
            last: Some(now() - 3_600_000),
            delay: None,
        }],
        ..Status::default()
    };
}

fn close(nesso: &mut Nesso) {
    if let Phase::Open(storage) = mem::replace(&mut nesso.phase, Phase::Opening) {
        storage
            .close()
            .map_err(|(_, error)| error)
            .expect("the sample is saved");
    }
}

fn reload(nesso: &mut Nesso, folder: &Path) {
    let loaded = load(folder, Start::Document, |_| {});
    nesso.phase = loaded.map_or_else(Phase::NotOpen, Phase::Open);
    nesso.start(plugins::bundled());
}

/// Deletes the folder of the scene, if this is one.
pub fn clean_up(nesso: &mut Nesso) {
    let Some(folder) = nesso.scene.take() else {
        return;
    };
    // Closed first, or it could still be writing there.
    if let Phase::Open(storage) = mem::replace(&mut nesso.phase, Phase::Closing) {
        storage.close().ok();
    }
    fs::remove_dir_all(folder).ok();
}

/// For tests and images. A window ends without it, so it cleans up on quitting.
impl Drop for Nesso {
    fn drop(&mut self) {
        clean_up(self);
    }
}

/// Leaves one of the previous Nesso where the window looks for it. Returns its file.
pub fn backup(folder: &Path) -> PathBuf {
    let id = |name: &str| json!({ "@id": name });
    let concept = |name: &str, relations: Json| json!({ "@id": name, "rdfs:label": name, "causes": relations });
    // The source is on the left.
    let map = |name: &str, [source, target]: [&str; 2], bend: f64| {
        json!({ "id": name, "name": name,
            "members": [
                { "id": source, "position": { "x": 0, "y": 0 }, "color": "sage", "bold": true },
                { "id": target, "position": { "x": 300, "y": 0 } },
            ],
            "relationBends": [
                { "source": source, "predicate": "causes", "target": target, "bend": bend },
            ],
        })
    };
    let concepts = json!([
        { "@id": "causes", "@type": "rdf:Property", "rdfs:label": "causes" },
        concept("Light", json!([id("Sugar"), id("Light")])),
        concept("Sugar", json!([id("Growth")])),
        concept("Growth", json!([])),
    ]);
    let maps = json!([
        map("Photosynthesis", ["Light", "Sugar"], 0.4),
        map("Plants", ["Sugar", "Growth"], -0.4),
    ]);
    write_backup(folder, concepts, maps)
}

fn write_backup(folder: &Path, graph: Json, maps: Json) -> PathBuf {
    let backup = json!({
        "format": "nesso-backup", "version": 2, "createdAt": "2026-12-22T09:15:00Z",
        "records": { "document": {
            "version": 13,
            "graph": { "schemaVersion": 4, "@graph": graph },
            "workspace": { "mapGroups": [], "pinnedMapIds": [], "maps": maps },
        } },
    });
    let backups = folder.join("previous/backups");
    let file = backups.join("nesso-auto-2026-12-22T09-15-00-000Z-a.json");
    fs::create_dir_all(backups).expect("the scene can make folders");
    fs::write(&file, backup.to_string()).expect("the scene can write a backup");
    file
}

/// Returns its folder.
fn empty(nesso: &mut Nesso) -> PathBuf {
    empty_with(nesso, plugins::bundled()).expect("a new folder opens")
}

pub fn empty_with(
    nesso: &mut Nesso,
    files: impl IntoIterator<Item = Sources>,
) -> Result<PathBuf, Error> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let folder = env::temp_dir().join(format!("nesso-scene-{}-{next}", process::id()));
    // One that was killed with the same process id left its folder.
    fs::remove_dir_all(&folder).ok();
    nesso.scene = Some(folder.clone());
    nesso.import.previous = Some(folder.join("previous"));
    let storage = Storage::open(&folder, || 0, |_| {})?;
    nesso.phase = Phase::Open(Box::new(storage));
    nesso.start(files);
    Ok(folder)
}

/// Returns the open project.
fn sample(nesso: &mut Nesso) -> String {
    empty(nesso);
    let mut create = |what: &str, fields: Json| create(nesso, what, fields);
    let psychology = create("group", json!({ "name": "Psychology" }));
    create("group", json!({ "name": "History" }));
    let note = "How we keep what we learn, and why we lose it.";
    let memory = json!({ "name": "Memory", "note": note, "group": psychology, "pinned": true });
    let memory = create("project", memory);
    let long = "Methods of research in the cognitive sciences";
    let long = create("project", json!({ "name": long, "group": psychology }));
    create("project", json!({ "name": "Reading list" }));
    create("project", json!({ "name": "" }));
    for name in ["Working memory", "Spaced repetition"] {
        create("concept", json!({ "name": name, "project": memory }));
    }
    let note = "Without review we forget most of what we learn within days.\n\nEach review makes \
                the curve flatter.";
    let curve = json!({ "name": "Forgetting curve", "note": note, "project": memory });
    let curve = create("concept", curve);
    let shared = json!({ "project": long, "concept": curve });
    nesso.run("project.add-concept", shared);
    details::go(nesso, Some(memory.clone()), None);
    memory
}
