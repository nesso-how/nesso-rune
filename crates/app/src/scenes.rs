//! The window in states worth a look, on made-up documents in temporary folders.

use crate::messages::Question;
use crate::window::{Nesso, Phase};
use nesso_host::{Error, ErrorCode, storage::Storage};
use rune::PointerPress;
use serde_json::{Value as Json, json};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, process};

type Scene = fn(&mut Nesso);

pub const SCENES: &[(&str, Scene)] = &[
    ("first-launch", empty),
    ("explorer", |n| {
        sample(n);
    }),
    ("explorer-narrow", |n| {
        sample(n);
        n.sidebar.set_width(200.0);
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
            only_here: 3,
            keep: false,
        });
    }),
    ("delete-group", |n| {
        sample(n);
        let (id, name) = (String::new(), "Psychology".into());
        n.question = Some(Question::DeleteGroup { id, name });
    }),
    ("problems", |n| {
        sample(n);
        n.problems.save = Some(full_disk());
        n.problems.backup = Some(full_disk());
        n.refused = Some("project.update: name must be text, not null".into());
    }),
    ("unsaved", |n| {
        sample(n);
        n.question = Some(Question::Unsaved(full_disk().message));
    }),
    ("not-open", |n| {
        let message = "The document is already open; close it there, or use that Nesso".into();
        let code = ErrorCode::InUse;
        n.phase = Phase::NotOpen(Error { code, message });
    }),
];

fn full_disk() -> Error {
    let message = "The disk can't be read or written (database or disk is full); check its free \
                   space and permissions, then try again";
    Error {
        code: ErrorCode::Disk,
        message: message.into(),
    }
}

fn empty(nesso: &mut Nesso) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let folder = env::temp_dir().join(format!("nesso-scene-{}-{next}", process::id()));
    if folder.exists() {
        fs::remove_dir_all(&folder).expect("the last scene's folder can be deleted");
    }
    let storage = Storage::open(&folder, || 0, |_| {}).expect("a new folder opens");
    nesso.phase = Phase::Open(Box::new(storage));
    nesso.show();
}

/// Returns the open project.
fn sample(nesso: &mut Nesso) -> String {
    empty(nesso);
    let mut create = |what: &str, fields: Json| {
        let answer = nesso.run(&format!("{what}.create"), fields);
        let answer = answer.expect("the sample is valid");
        answer["id"].as_str().expect("it has an id").to_owned()
    };
    let psychology = create("group", json!({ "name": "Psychology" }));
    create("group", json!({ "name": "History" }));
    let memory = json!({ "name": "Memory", "group": psychology, "pinned": true });
    let memory = create("project", memory);
    let long = "Methods of research in the cognitive sciences";
    create("project", json!({ "name": long, "group": psychology }));
    create("project", json!({ "name": "Reading list" }));
    create("project", json!({ "name": "" }));
    for name in ["Working memory", "Forgetting curve", "Spaced repetition"] {
        create("concept", json!({ "name": name, "project": memory }));
    }
    nesso.explorer.open = Some(memory.clone());
    memory
}
