//! Plugins in a folder of this computer.

use super::*;
use crate::plugins::folder::{JOINERS, is_line, read};
use crate::storage::tests::{link_dir, unlink_dir};
use nesso_core::Types;
use std::{fs, path::Path};

fn these(names: &[&str]) -> Types {
    Types::These(names.iter().map(|&name| name.into()).collect())
}

fn agreed(read: &[&str], write: &[&str]) -> Agreed {
    Agreed {
        folder: "/tally".into(),
        read: these(read),
        write: these(write),
    }
}

/// `tally`, whose only command gives this back.
fn answering(answer: &str, manifest: &Json) -> Result<Sources, Error> {
    let code = format!("module.exports = {{ commands: {{ test: () => {answer} }} }};");
    let mut manifest = manifest.clone();
    manifest["commands"] = json!({ "test": { "label": "Test" } });
    Ok(Sources::single(code).with("package.json", package(&manifest)))
}

impl Nesso {
    fn load(&mut self, agreed: &Agreed, files: Result<Sources, Error>) -> Result<(), Error> {
        self.plugins.load("tally", agreed, files, &mut self.storage)
    }

    fn answer(&mut self) -> Result<Json, Error> {
        self.run("tally.test", json!({}))
    }
}

#[test]
fn a_new_version_takes_the_place_of_the_one_before_unless_it_is_wrong() {
    let mut nesso = Nesso::new();
    let agreed = agreed(&["concept", "project"], &["project"]);
    // The first time there is nothing to go back to.
    let error = nesso.load(&agreed, answering("null.x)", &manifest()));
    assert!(!error.unwrap_err().message.contains("from before"));
    assert!(nesso.plugins.refusal("tally").is_some());

    nesso.load(&agreed, answering("1", &manifest())).unwrap();
    assert!(nesso.plugins.refusal("tally").is_none());
    assert_eq!(nesso.answer(), Ok(json!(1)));
    let mut second = manifest();
    second["label"] = json!("Second");
    second["icon"] = json!("map");
    nesso.load(&agreed, answering("2", &second)).unwrap();
    assert_eq!(nesso.answer(), Ok(json!(2)));

    let missing = Error::new(ErrorCode::NoPluginFolder, "gone");
    let mut icon = manifest();
    icon["icon"] = json!("rocket");
    for wrong in [
        answering("null.x)", &manifest()),
        answering("3", &icon),
        Err(missing),
    ] {
        let error = nesso.load(&agreed, wrong).unwrap_err();
        assert!(error.message.contains("The version from before"), "{error}");
        assert_eq!(nesso.answer(), Ok(json!(2)));
        assert!(nesso.plugins.refusal("tally").is_none());
    }
    let about = &nesso.plugins.about;
    assert_eq!((about.len(), &*about[0].label), (1, "Second"));
    assert_eq!(about[0].icon, Some("map"));
    assert!(about[0].in_folder);

    nesso.load(&agreed, answering("3", &manifest())).unwrap();
    assert_eq!(nesso.plugins.about[0].icon, None);
}

#[test]
fn what_was_agreed_to_is_all_that_a_new_version_can_do() {
    let mut nesso = Nesso::new();
    let full = agreed(&["concept", "project"], &["project"]);
    nesso.load(&full, answering("1", &manifest())).unwrap();
    let with = |read: Json, write: Json| {
        let mut manifest = manifest();
        manifest["read"] = read;
        manifest["write"] = write;
        answering("2", &manifest)
    };
    for more in [
        with(json!(["concept", "relation"]), json!(["project"])),
        with(json!([]), json!(["concept"])),
        with(json!("all"), json!([])),
        with(json!([]), json!("all")),
    ] {
        let error = nesso.load(&full, more).unwrap_err();
        assert_eq!(error.code, ErrorCode::PluginWantsMore);
        assert_eq!(nesso.answer(), Ok(json!(1)));
    }
    // Its own types are never asked about, and reading what it writes is part of writing.
    let less = with(json!(["tally.count", "project"]), json!([]));
    nesso.load(&full, less).unwrap();
    assert_eq!(nesso.answer(), Ok(json!(2)));

    let mut other = manifest();
    other["id"] = json!("tallies");
    other["types"] = json!({});
    let error = nesso.load(&full, answering("3", &other)).unwrap_err();
    assert!(
        error.message.contains("now has the plugin tallies"),
        "{error}"
    );
}

#[test]
fn a_question_is_needed_only_for_more_or_for_another_folder() {
    let some = agreed(&["concept"], &["project"]);
    assert!(some.is_within(&some));
    assert!(agreed(&[], &[]).is_within(&some));
    let all = Agreed {
        read: Types::All,
        ..some.clone()
    };
    assert!(some.is_within(&all));
    assert!(!all.is_within(&some));
    assert!(!agreed(&["concept", "group"], &[]).is_within(&some));
    assert!(!agreed(&[], &["concept"]).is_within(&some));
    let elsewhere = Agreed {
        folder: "/tally/copy".into(),
        ..some.clone()
    };
    assert!(!elsewhere.is_within(&some));
}

#[test]
fn a_folder_never_takes_the_place_of_a_bundled_plugin_and_can_be_off() {
    let mut nesso = Nesso::new();
    nesso.enable(json!({ "test": { "label": "Test" } }), "return 1");
    let agreed = agreed(&["concept", "project"], &["project"]);
    let error = nesso
        .load(&agreed, answering("2", &manifest()))
        .unwrap_err();
    assert!(error.message.contains("already has"), "{error}");
    assert_eq!(nesso.answer(), Ok(json!(1)));

    let mut nesso = Nesso::new();
    nesso.plugins.off.insert("tally".into());
    nesso.load(&agreed, answering("2", &manifest())).unwrap();
    let missing = nesso.plugins.why_missing("tally.test").unwrap();
    assert_eq!(missing.code, ErrorCode::PluginOff);
    // Its records can still be read.
    let counts = nesso.storage.document().list("tally.count", &Fields::new());
    assert_eq!(counts, Ok(Vec::new()));
}

/// As the error tells an agent to do, with the version that made them still there.
#[test]
fn records_of_an_old_format_are_deleted_by_hand() {
    let agreed = agreed(&["concept", "project"], &["project"]);
    let code = format!(
        "{COUNT} module.exports = {{ commands: {{ test: () => count({{ concept: '{}' }}) }} }};",
        &*id('a')
    );
    let mut first = manifest();
    first["commands"] = json!({ "test": { "label": "Test" } });
    let first = Sources::single(code).with("package.json", package(&first));
    let mut changed = manifest();
    changed["types"]["count"]["fields"]["times"] = json!("text");
    let delete = "nesso.apply(nesso.list('tally.count').map((it) => ({ delete: it.id })))";

    for reopened in [false, true] {
        let mut nesso = Nesso::new();
        nesso.load(&agreed, Ok(first.clone())).unwrap();
        nesso.answer().unwrap();
        if reopened {
            // Refused from the start, so nothing but the document knows the old format.
            let Nesso {
                storage, folder, ..
            } = nesso;
            storage.close().map_err(|(_, error)| error).unwrap();
            nesso = Nesso::open(folder);
        }
        let error = nesso.load(&agreed, answering("2", &changed)).unwrap_err();
        let old = ErrorCode::Core(Core::RecordTypeInUse);
        assert_eq!((error.code, nesso.records().len()), (old, 2));
        for says in [
            "the person in the chat",
            "nesso run",
            r#"list("tally.TYPE")"#,
        ] {
            assert!(error.message.contains(says), "{error}");
        }
        assert_eq!(error.message.contains("from before"), !reopened);

        let agent = editor("claude");
        let Nesso {
            plugins, storage, ..
        } = &mut nesso;
        plugins.run_script(delete, &agent, storage).unwrap();
        for (command, left) in [("history.undo", 1), ("history.redo", 0)] {
            storage.run(command, json!({}), &person()).unwrap();
            let counts = storage.document().list("tally.count", &Fields::new());
            assert_eq!(counts.unwrap().len(), left);
        }
        nesso.load(&agreed, answering("2", &changed)).unwrap();
        assert_eq!((nesso.answer(), nesso.records().len()), (Ok(json!(2)), 1));
    }
}

fn write(folder: &Path, path: &str, text: &str) {
    let path = folder.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn a_folder_is_read_as_it_is_and_never_forever() {
    let folder = Folder::new();
    let root = fs::canonicalize(&folder.0).unwrap();
    let error = read(&root).unwrap_err();
    assert!(error.message.contains("has no package.json"), "{error}");
    write(&root, "package.json", &package(&manifest()));
    write(&root, "lib/one.ts", "1");
    write(&root, "lib/types.d.ts", "no");
    write(&root, "notes.md", "no");
    write(&root, ".git/hook.js", "no");
    // Links are followed, also twice to the same place.
    link_dir(&root.join("lib"), &root.join("again"));
    #[cfg(unix)]
    std::os::unix::fs::symlink("/none", root.join("nowhere.js")).unwrap();
    let files = read(&root).unwrap();
    let paths: Vec<_> = files.paths().collect();
    assert_eq!(paths, ["again/one.ts", "lib/one.ts", "package.json"]);

    // Two that go round, each through the other.
    link_dir(&root.join("lib"), &root.join("lib/back"));
    let error = read(&root).unwrap_err();
    assert!(error.message.contains("remove the link"), "{error}");
    unlink_dir(&root.join("lib/back"));
    for n in 0..2_000 {
        write(&root, &format!("many/{n}.txt"), "");
    }
    let error = read(&root).unwrap_err();
    assert!(error.message.contains("more than 2000 files"), "{error}");
}

#[test]
fn a_folder_that_leads_elsewhere_is_another() {
    let parent = Folder::new();
    let parent = fs::canonicalize(&parent.0).unwrap();
    let folder = parent.join("tally");
    let mut nesso = manifest();
    nesso["icon"] = json!("map");
    write(&folder, "package.json", &package(&nesso));
    let plugin = Candidate::read(&folder, []).unwrap();
    assert_eq!(plugin.icon, Some("map"));
    let agreed = plugin.wants;
    assert_eq!(agreed.folder, folder);
    agreed.read().unwrap();
    let link = parent.join("link");
    link_dir(&folder, &link);
    assert_eq!(Candidate::read(&link, []).unwrap().wants, agreed);
    fs::rename(&folder, parent.join("other")).unwrap();
    assert_eq!(agreed.read().unwrap_err().code, ErrorCode::NoPluginFolder);
    link_dir(&parent.join("other"), &folder);
    assert_eq!(agreed.read().unwrap_err().code, ErrorCode::NoPluginFolder);
}

#[test]
fn a_theme_a_taken_id_and_a_text_that_hides_something_are_refused() {
    let folder = Folder::new();
    let refused = |nesso: Json, says: &str| {
        write(&folder.0, "package.json", &package(&nesso));
        let taken = Sources::new().with("package.json", package(&manifest()));
        let error = Candidate::read(&folder.0, [taken]).unwrap_err();
        assert!(error.message.contains(says), "{error}");
    };
    refused(manifest(), "already has a plugin called tally");
    let theme: Json =
        serde_json::from_str(include_str!("../../../../../plugins/mist/package.json")).unwrap();
    refused(theme["nesso"].clone(), "mist is a theme");
    let hidden = [
        "Tally\nIt can read nothing",
        "Tally \u{202e}!",
        "a\u{200b}",
        " ",
        &"a".repeat(61),
    ];
    for label in hidden {
        let mut nesso = manifest();
        nesso["id"] = json!("tallies");
        nesso["label"] = json!(label);
        refused(nesso, "nesso.label must be");
    }
    assert!(is_line("Conta gli studi, “è” 日本", 60, &[]));
    for hidden in "\u{34f}\u{115f}\u{1160}\u{17b4}\u{180b}\u{180e}\u{fffa}\u{1bca0}\u{1d173}\u{2800}\u{3164}\u{fe00}\u{ffa0}\u{e0041}".chars()
    {
        assert!(
            !is_line(&format!("Tally{hidden}"), 60, JOINERS),
            "{hidden:?}"
        );
    }
    for &joiner in JOINERS {
        let text = format!("Tally{joiner}");
        assert!(is_line(&text, 60, JOINERS) && !is_line(&text, 60, &[]));
        assert!(!is_line(&joiner.to_string(), 60, JOINERS));
    }
    let mut nesso = manifest();
    nesso["id"] = json!("tallies");
    let hidden = folder.0.join("a\u{200d}b");
    write(&hidden, "package.json", &package(&nesso));
    let error = Candidate::read(&hidden, []).unwrap_err();
    assert!(error.message.contains("The path of the folder"), "{error}");
}

#[test]
fn a_type_of_nesso_is_never_a_plugin_s_own() {
    let mut nesso = manifest();
    nesso["write"] = json!(["membership"]);
    let files = Sources::new().with("package.json", package(&nesso));
    let mut manifest = Manifest::of(&files, "en").unwrap();
    // No manifest can have it, but this must hold by itself.
    manifest.id = "membership".into();
    let wanted = Agreed::wanted("/tally".as_ref(), &manifest);
    assert_eq!(wanted.write, these(&["membership"]));
}
