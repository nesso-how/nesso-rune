//! Export and Import, and what they need of Nesso.

use super::*;
use crate::storage::tests::{apply, text};
use nesso_core::{Id, Operation};
use proptest::{collection::vec, option, prelude::*};

fn bundled(name: &str) -> Sources {
    let files = format!("{}/../../plugins/{name}", env!("CARGO_MANIFEST_DIR"));
    Sources::from_dir(files).unwrap()
}

fn open(with: &[&str]) -> Nesso {
    let mut nesso = Nesso::open(Folder::new());
    for name in with {
        nesso
            .plugins
            .enable(bundled(name), &mut nesso.storage)
            .unwrap();
    }
    nesso
}

const ALL: [&str; 4] = ["export", "import", "maps", "review"];

/// A made-up id.
fn uuid(kind: u32, n: usize) -> Id {
    format!("{kind:08x}-0000-4000-8000-{n:012x}").into()
}

fn create<const N: usize>(type_name: &str, id: Id, fields: [(&str, Value); N]) -> Operation {
    Operation::Create {
        type_name: type_name.into(),
        id: Some(id),
        fields: fields.map(|(name, value)| (name.into(), value)).into(),
    }
}

/// Every record, with what it points to in place of the ids. So two documents with the same content
/// are equal, as long as no two records of either are.
fn described(nesso: &Nesso) -> Vec<String> {
    fn describe(record: &Record, nesso: &Nesso) -> String {
        let document = nesso.storage.document();
        let fields = record.fields.iter().map(|(name, value)| match value {
            Value::Ref(id) => format!("{name}: ({})", describe(document.get(id).unwrap(), nesso)),
            value => format!("{name}: {value:?}"),
        });
        let fields = fields.collect::<Vec<_>>().join(", ");
        format!("{} {} {fields}", record.type_name, record.version)
    }
    let document = nesso.storage.document();
    let all = document.types().flat_map(|(name, _)| {
        let records = document.list(name, &Fields::new()).unwrap();
        records.into_iter().map(|record| describe(&record, nesso))
    });
    let mut all: Vec<_> = all.collect();
    all.sort();
    all
}

impl Nesso {
    fn export(&mut self, params: Json) -> Json {
        let file = self.run("export.json", params).unwrap();
        serde_json::from_str(file["contents"].as_str().unwrap()).unwrap()
    }

    fn import(&mut self, file: &Json) -> Result<Json, Error> {
        self.run("import.json", json!({ "file": file.to_string() }))
    }
}

/// Two projects that share a concept, of which only the first is in a group. Both are on maps, and
/// all three concepts have a rating.
fn sample() -> Nesso {
    let mut nesso = open(&ALL);
    let to = |kind, n| Value::Ref(uuid(kind, n));
    let [group, project, concept, kind, relation, answer] = [1, 2, 3, 4, 5, 6];
    let mut operations = vec![
        create(
            "group",
            uuid(group, 0),
            [("name", text("Nature")), ("order", Value::Number(1.0))],
        ),
        create(
            "project",
            uuid(project, 0),
            [("name", text("Sky: day/night")), ("group", to(group, 0))],
        ),
        create(
            "project",
            uuid(project, 1),
            [("name", text("Sea")), ("order", Value::Number(3.0))],
        ),
        create("relation-type", uuid(kind, 0), [("name", text("lights"))]),
        create("relation-type", uuid(kind, 1), [("name", text("moves"))]),
    ];
    for (n, name) in ["Sun", "Moon", "Tide"].into_iter().enumerate() {
        operations.push(create("concept", uuid(concept, n), [("name", text(name))]));
        let at = Value::Date(n as i64);
        let fields = [
            ("concept", to(concept, n)),
            ("at", at),
            ("rating", Value::Number(3.0)),
        ];
        operations.push(create("review.answer", uuid(answer, n), fields));
    }
    for (n, (source, target)) in [(0, 1), (1, 2)].into_iter().enumerate() {
        let ends = [
            ("source", to(concept, source)),
            ("target", to(concept, target)),
            ("type", to(kind, n)),
        ];
        operations.push(create("relation", uuid(relation, n), ends));
    }
    for (p, c) in [(0, 0), (0, 1), (1, 1), (1, 2)] {
        let id: Id = format!("membership:{}:{}", uuid(project, p), uuid(concept, c)).into();
        let node = format!("maps.node:{id}").into();
        let ends = [("project", to(project, p)), ("concept", to(concept, c))];
        operations.push(create("membership", id.clone(), ends));
        let place = [
            ("membership", Value::Ref(id)),
            ("x", Value::Number(0.5)),
            ("y", Value::Number(-2.0)),
        ];
        operations.push(create("maps.node", node, place));
    }
    apply(&mut nesso.storage, operations).unwrap();
    nesso
}

/// A plugin with records that need nothing of Nesso's, and some that point to personal ones.
fn add_notes(nesso: &mut Nesso) {
    let to = |type_name: &str| json!({ "ref": type_name });
    let mood = json!({ "ref": "notes.mood", "optional": true });
    let manifest = json!({
        "id": "notes",
        "api": "0.1",
        "label": "Notes",
        "types": {
            "page": { "version": 1, "fields": { "title": "text" } },
            "line": { "version": 1, "fields": { "page": to("notes.page"), "concept": to("concept"), "mood": mood } },
            "mood": { "version": 1, "personal": true, "fields": { "concept": to("concept") } },
            "why": { "version": 1, "fields": { "mood": to("notes.mood") } },
        },
        "read": ["concept"],
    });
    nesso.add(&manifest, "").unwrap();
}

/// How many records of each type there are in a file.
fn counts(file: &Json) -> Json {
    let mut counts = BTreeMap::<_, usize>::new();
    for node in file["@graph"].as_array().unwrap() {
        *counts.entry(node["@type"].as_str().unwrap()).or_default() += 1;
    }
    json!(counts)
}

#[test]
fn a_file_takes_everything_to_an_empty_document_in_one_step() {
    let mut from = sample();
    let before = described(&from);
    let file = from.export(json!({ "include-personal": true }));
    assert_eq!(described(&from), before);
    let step = from.storage.document().next_undo().unwrap();
    assert_eq!(&*step.command, "test", "exporting is nothing to undo");

    let mut to = open(&ALL);
    let made = to.import(&file).unwrap();
    assert_eq!(made["projects"].as_array().unwrap().len(), 2);
    assert_eq!(described(&to), before);
    // All with new ids.
    assert!(to.storage.document().get(&uuid(3, 0)).is_none());
    to.run("history.undo", json!({})).unwrap();
    assert_eq!(described(&to), Vec::<String>::new());
    assert!(to.storage.document().next_undo().is_none());
}

/// Its field has the name that JSON-LD often gives to what a record is.
#[test]
fn a_relation_keeps_its_type() {
    let file = sample().export(json!({}));
    let mut nodes = file["@graph"].as_array().unwrap().iter();
    let relation = nodes.find(|it| it["@id"] == *uuid(5, 0)).unwrap();
    assert_eq!(relation["@type"], "relation");
    assert_eq!(relation["fields"]["type"], json!({ "@id": *uuid(4, 0) }));

    let mut to = open(&ALL);
    to.import(&file).unwrap();
    let document = to.storage.document();
    let relations = document.list("relation", &Fields::new()).unwrap();
    let kinds = relations.iter().map(|it| match &it.fields["type"] {
        Value::Ref(id) => document.get(id).unwrap().fields["name"].clone(),
        other => other.clone(),
    });
    let mut kinds: Vec<_> = kinds.map(|name| format!("{name:?}")).collect();
    kinds.sort();
    assert_eq!(
        kinds,
        ["lights", "moves"].map(|name| format!("{:?}", text(name)))
    );
}

#[test]
fn personal_data_is_in_the_file_only_if_asked_for() {
    let mut nesso = sample();
    let file = nesso.export(json!({}));
    let expected = json!({
        "concept": 3, "group": 1, "maps.node": 4, "membership": 4, "project": 2, "relation": 2,
        "relation-type": 2,
    });
    assert_eq!(counts(&file), expected);
    assert!(file["nesso"]["types"].get("review.answer").is_none());
    let file = nesso.export(json!({ "include-personal": true }));
    assert_eq!(counts(&file)["review.answer"], 3);

    // Without its plugin, nobody can say what a record is about.
    let Nesso {
        storage, folder, ..
    } = nesso;
    storage.close().map_err(|(_, error)| error).unwrap();
    let storage = folder.open().unwrap();
    let mut nesso = Nesso {
        storage,
        folder,
        ..open(&[])
    };
    nesso
        .plugins
        .enable(bundled("export"), &mut nesso.storage)
        .unwrap();
    let file = nesso.export(json!({}));
    assert_eq!(counts(&file)["concept"], 3);
    assert!(counts(&file).get("maps.node").is_none());
    let file = nesso.export(json!({ "include-personal": true }));
    assert_eq!(counts(&file)["maps.node"], 4);
}

/// With all the plugins, but Maps and Review off. A day after the others, so that there is a new
/// backup of what is in the folder.
fn turned_off(folder: Folder) -> Nesso {
    let tomorrow = || 100_000 * 86_400_000;
    let mut nesso = Nesso {
        storage: Storage::open(&folder.0, tomorrow, |_| {}).unwrap(),
        plugins: plugins("en"),
        folder,
        asked: Ok(Asked::default()),
    };
    nesso.plugins.off = ["maps", "review"].map(String::from).into();
    for name in ALL {
        let files = bundled(name);
        nesso.plugins.enable(files, &mut nesso.storage).unwrap();
    }
    nesso
}

#[test]
fn a_plugin_that_is_off_loses_no_data() {
    let mut nesso = sample();
    let before = described(&nesso);
    let files = [false, true].map(|personal| json!({ "include-personal": personal }));
    let exported = files.clone().map(|params| nesso.export(params));
    let Nesso {
        storage, folder, ..
    } = nesso;
    storage.close().map_err(|(_, error)| error).unwrap();

    let mut nesso = turned_off(folder);
    assert_eq!(described(&nesso), before);
    let own: Vec<_> = nesso.plugins.own_commands().map(|it| &*it.id).collect();
    assert_eq!(own, ["export.image", "export.json", "import.json"]);
    assert_eq!(files.map(|params| nesso.export(params)), exported);
    // Also in a document where they have never been on.
    let mut new = turned_off(Folder::new());
    new.import(&exported[1]).unwrap();
    assert_eq!(described(&new), before);

    nesso.storage.settle();
    let latest = &crate::storage::backups(&nesso.folder.0).unwrap()[0].path;
    let copy = Folder::new();
    std::fs::create_dir_all(&copy.0).unwrap();
    std::fs::copy(latest, copy.0.join("nesso.db")).unwrap();
    assert_eq!(described(&turned_off(copy)), before);

    let count = |nesso: &Nesso, name| {
        let records = nesso.storage.document().list(name, &Fields::new());
        records.unwrap().len()
    };
    for (command, id, nodes, answers) in [
        ("concept.delete", uuid(3, 1), 2, 2),
        ("project.delete", uuid(2, 0), 2, 3),
    ] {
        nesso.run(command, json!({ "id": *id })).unwrap();
        let after = described(&nesso);
        assert_eq!(count(&nesso, "maps.node"), nodes, "{command}");
        assert_eq!(count(&nesso, "review.answer"), answers, "{command}");
        nesso.run("history.undo", json!({})).unwrap();
        assert_eq!(described(&nesso), before, "{command}");
        nesso.run("history.redo", json!({})).unwrap();
        assert_eq!(described(&nesso), after, "{command}");
        nesso.run("history.undo", json!({})).unwrap();
    }
}

#[test]
fn a_plugin_that_is_off_is_exported_also_if_its_declaration_changed() {
    let manifest = |title: &str| {
        let types = json!({ "page": { "version": 1, "fields": { "title": title } } });
        json!({ "id": "notes", "api": "0.1", "label": "Notes", "types": types })
    };
    let mut nesso = open(&["export"]);
    nesso.add(&manifest("text"), "").unwrap();
    let page = create("notes.page", uuid(7, 0), [("title", text("Monday"))]);
    apply(&mut nesso.storage, vec![page]).unwrap();

    nesso.plugins = plugins("en");
    nesso.plugins.off = ["notes".to_owned()].into();
    let export = bundled("export");
    nesso.plugins.enable(export, &mut nesso.storage).unwrap();
    nesso.add(&manifest("number"), "").unwrap();
    assert_eq!(counts(&nesso.export(json!({}))), json!({ "notes.page": 1 }));
}

#[test]
fn what_points_to_personal_data_leaves_without_it() {
    let mut nesso = sample();
    add_notes(&mut nesso);
    let [concept, page, mood] = [uuid(3, 0), uuid(7, 0), uuid(7, 1)];
    let to = |id: &Id| Value::Ref(id.clone());
    let line = [
        ("page", to(&page)),
        ("concept", to(&concept)),
        ("mood", to(&mood)),
    ];
    let operations = vec![
        create("notes.page", page.clone(), [("title", text("Monday"))]),
        create("notes.mood", mood.clone(), [("concept", to(&concept))]),
        create("notes.line", uuid(7, 2), line),
        create("notes.why", uuid(7, 3), [("mood", to(&mood))]),
    ];
    apply(&mut nesso.storage, operations).unwrap();
    for params in [json!({}), json!({ "project": *uuid(2, 0) })] {
        let file = nesso.export(params);
        assert!(!file.to_string().contains(&*mood));
        let counts = counts(&file);
        assert_eq!(counts["notes.line"], 1);
        assert!(counts.get("notes.why").is_none(), "it needs the mood");
        let mut to = open(&ALL);
        add_notes(&mut to);
        to.import(&file).unwrap();
    }
}

#[test]
fn a_project_leaves_with_what_belongs_to_it() {
    let mut nesso = sample();
    add_notes(&mut nesso);
    // The first page is about the project only through its line, and the others about none of it.
    let page = |n| create("notes.page", uuid(7, n), [("title", text(""))]);
    let line = |n, page, concept| {
        let fields = [
            ("page", Value::Ref(uuid(7, page))),
            ("concept", Value::Ref(uuid(3, concept))),
        ];
        create("notes.line", uuid(8, n), fields)
    };
    let operations = vec![page(0), page(1), page(2), line(0, 0, 0), line(1, 1, 2)];
    apply(&mut nesso.storage, operations).unwrap();
    let params = json!({ "project": *uuid(2, 0), "include-personal": true });
    let answer = nesso.run("export.json", params.clone()).unwrap();
    assert_eq!(answer["name"], "Sky: day/night.json");
    let file = nesso.export(params);
    let expected = json!({
        "concept": 2, "maps.node": 2, "membership": 2, "notes.line": 1, "notes.page": 1,
        "project": 1, "relation": 1, "relation-type": 1, "review.answer": 2,
    });
    assert_eq!(counts(&file), expected);
    let nodes = file["@graph"].as_array().unwrap();
    let project = nodes
        .iter()
        .find(|node| node["@type"] == "project")
        .unwrap();
    assert_eq!(
        project["fields"],
        json!({ "name": "Sky: day/night" }),
        "its group stays out"
    );
    // It would refuse a reference to something that isn't there.
    let mut to = open(&ALL);
    add_notes(&mut to);
    to.import(&file).unwrap();
}

#[test]
fn what_is_imported_joins_what_was_there() {
    let mut nesso = open(&ALL);
    let kinds = vec![
        create("relation-type", uuid(9, 0), [("name", text("Moves "))]),
        create("relation-type", uuid(9, 1), [("name", text("other"))]),
        create(
            "project",
            uuid(9, 2),
            [("name", text("Mine")), ("order", Value::Number(7.5))],
        ),
        create(
            "group",
            uuid(9, 3),
            [("name", text("Old")), ("order", Value::Number(4.0))],
        ),
    ];
    apply(&mut nesso.storage, kinds).unwrap();
    let mut file = sample().export(json!({}));
    // Two of the file with one name stay two, or their relations could become identical.
    for node in file["@graph"].as_array_mut().unwrap() {
        if node["@type"] == "relation-type" {
            node["fields"]["name"] = "moves".into();
        }
    }
    nesso.import(&file).unwrap();
    let list = |name| nesso.storage.document().list(name, &Fields::new()).unwrap();
    assert_eq!(list("relation-type").len(), 3);
    let reused = Value::Ref(uuid(9, 0));
    let relations = list("relation").into_iter();
    assert_eq!(
        relations.filter(|it| it.fields["type"] == reused).count(),
        1
    );
    let names = |nesso: &Nesso, type_name| -> Vec<_> {
        let all = crate::ordered(nesso.storage.document(), type_name).into_iter();
        all.map(|it| it.fields["name"].clone()).collect()
    };
    let sky = "Sky: day/night";
    assert_eq!(names(&nesso, "project"), ["Mine", "Sea", sky].map(text));
    assert_eq!(names(&nesso, "group"), ["Old", "Nature"].map(text));

    // Again is another copy. With 9 added to them, these two orders would be the same number.
    for node in file["@graph"].as_array_mut().unwrap() {
        match node["fields"]["name"].as_str() {
            Some("Sea") => node["fields"]["order"] = 0.30000000000000004.into(),
            Some(name) if name == sky => node["fields"]["order"] = 0.3.into(),
            _ => {}
        }
    }
    nesso.import(&file).unwrap();
    let expected = ["Mine", "Sea", sky, "Sea", sky].map(text);
    assert_eq!(names(&nesso, "project"), expected);
    let projects = nesso.storage.document().list("project", &Fields::new());
    assert_eq!(projects.unwrap().len(), 5);
}

#[test]
fn what_is_already_here_is_used_again() {
    let mut nesso = sample();
    let count = |nesso: &Nesso, name| {
        let records = nesso.storage.document().list(name, &Fields::new());
        records.unwrap().len()
    };
    let counts = |nesso: &Nesso| {
        let types = [
            "project",
            "maps.node",
            "concept",
            "relation",
            "review.answer",
        ];
        types.map(|name| count(nesso, name))
    };
    assert_eq!(counts(&nesso), [2, 4, 3, 2, 3]);
    let file = nesso.export(json!({ "include-personal": true }));
    let answer = nesso.import(&file).unwrap();
    assert_eq!(counts(&nesso), [4, 8, 3, 2, 3]);
    assert_eq!(
        answer["message"],
        "Imported 2 projects and 3 concepts\n3 concepts were already here."
    );

    // A concept with another note is another one, and so is what is about it. An empty note is none.
    let mut other = file.clone();
    for node in other["@graph"].as_array_mut().unwrap() {
        match node["fields"]["name"].as_str() {
            Some("Sun") => node["fields"]["note"] = "A star".into(),
            Some("Moon") => node["fields"]["note"] = "".into(),
            _ => {}
        }
    }
    nesso.import(&other).unwrap();
    assert_eq!(counts(&nesso), [6, 12, 4, 3, 4]);
}

/// The records of a plugin, by what it declares: Import knows none of them.
#[test]
fn what_is_about_a_concept_already_here_follows_its_type() {
    let about = |more: Json| {
        let mut declared = json!({
            "version": 1, "fields": { "concept": { "ref": "concept" }, "text": "text" },
        });
        let more = more.as_object().unwrap().clone();
        declared.as_object_mut().unwrap().extend(more);
        declared
    };
    let manifest = json!({
        "id": "cards",
        "api": "0.1",
        "label": "Cards",
        "types": {
            "card": about(json!({})),
            "color": about(json!({ "key": ["concept"] })),
            "try": about(json!({ "personal": true })),
            "hint": {
                "version": 1, "fields": { "try": { "ref": "cards.try" }, "text": "text" },
            },
        },
        "read": ["concept"],
    });
    let [shared, only_theirs] = [uuid(3, 0), uuid(3, 1)];
    let open = |records: &[(&str, &Id, &str)]| {
        let mut nesso = open(&["export", "import"]);
        nesso.add(&manifest, "").unwrap();
        let concepts = [(&shared, "Sun"), (&only_theirs, "Moon")];
        let concepts =
            concepts.map(|(id, name)| create("concept", id.clone(), [("name", text(name))]));
        let mut operations = Vec::from(concepts);
        for (n, (kind, concept, said)) in records.iter().enumerate() {
            let id = match *kind {
                "color" => format!("cards.color:{concept}").into(),
                _ => uuid(7, n),
            };
            if *kind == "try" {
                let hint = [("try", Value::Ref(id.clone())), ("text", text(said))];
                operations.push(create("cards.hint", uuid(8, n), hint));
            }
            let fields = [
                ("concept", Value::Ref((*concept).clone())),
                ("text", text(said)),
            ];
            operations.push(create(&format!("cards.{kind}"), id, fields));
        }
        apply(&mut nesso.storage, operations).unwrap();
        nesso
    };
    let mut theirs = open(&[
        ("card", &shared, "same"),
        ("card", &shared, "theirs"),
        ("color", &shared, "theirs"),
        ("color", &only_theirs, "theirs"),
        ("try", &shared, "same"),
        ("try", &shared, "theirs"),
        ("try", &only_theirs, "theirs"),
    ]);
    let file = theirs.export(json!({ "include-personal": true }));
    let mut mine = open(&[
        ("card", &shared, "same"),
        ("card", &shared, "mine"),
        ("color", &shared, "mine"),
        ("try", &shared, "same"),
        ("try", &shared, "mine"),
    ]);
    let answer = mine.import(&file).unwrap();
    let texts = |name| {
        let records = mine.storage.document().list(name, &Fields::new()).unwrap();
        let mut texts: Vec<_> = records.iter().map(|it| it.fields["text"].clone()).collect();
        texts.sort_by_key(|text| format!("{text:?}"));
        texts
    };
    assert_eq!(texts("cards.card"), ["mine", "same", "theirs"].map(text));
    assert_eq!(texts("cards.color"), ["mine", "theirs"].map(text));
    assert_eq!(texts("cards.try"), ["mine", "same", "theirs"].map(text));
    assert_eq!(texts("cards.hint"), ["mine", "same", "theirs"].map(text));
    let said = "Imported 0 projects and 2 concepts\n2 concepts were already here. In 1 case your \
                data stayed, instead of that of the file.";
    assert_eq!(answer["message"], said);
}

#[test]
fn a_file_that_is_not_right_changes_nothing() {
    let file = sample().export(json!({ "include-personal": true }));
    let at = |type_name: &str| {
        let nodes = file["@graph"].as_array().unwrap();
        let found = nodes.iter().position(|node| node["@type"] == type_name);
        format!("/@graph/{}", found.unwrap())
    };
    let (concept, relation) = (at("concept"), at("relation"));
    let edited = |path: &str, value: Json| {
        let mut file = file.clone();
        *file.pointer_mut(path).unwrap() = value;
        file.to_string()
    };
    let twice = edited(&concept, file.pointer(&at("project")).unwrap().clone());
    let deep = "[".repeat(1_000_000);
    let mut nesso = open(&ALL);
    for (file, problem) in [
        ("", "isn't valid JSON"),
        ("{", "isn't valid JSON"),
        (&deep, "isn't valid JSON"),
        ("null", "wasn't exported by Nesso"),
        (r#"{ "nesso": [] }"#, "wasn't exported by Nesso"),
        (
            &edited("/nesso/version", 2.into()),
            "another version of Nesso",
        ),
        (
            &edited("/nesso/types", Json::Null),
            "nesso.types must be an object",
        ),
        (&edited("/nesso/types", json!({})), "have another form"),
        (
            &edited("/nesso/types/concept/version", 2.into()),
            "Update Nesso here",
        ),
        (
            &edited("/nesso/types/maps.node/version", 2.into()),
            "Update the maps plugin here",
        ),
        (
            &edited("/nesso/types/maps.node/version", 0.into()),
            "Update the maps plugin where the file was made",
        ),
        (
            &edited("/nesso/types/maps.node/key", json!([])),
            "Update the maps plugin both here and where",
        ),
        (&edited("/@graph", json!({})), "@graph must be the list"),
        (&edited("/@graph/0", Json::Null), "@graph[0] must have"),
        (
            &edited(&format!("{concept}/@type"), "cards.deck".into()),
            "plugins that aren't here: cards",
        ),
        (
            &edited(&format!("{concept}/@type"), "__proto__".into()),
            "aren't here",
        ),
        (&edited(&format!("{concept}/fields/name"), 1.into()), "name"),
        (
            &edited(
                &format!("{concept}/fields"),
                json!({ "name": "", "other": 1 }),
            ),
            "other",
        ),
        (
            &edited(&format!("{relation}/fields/source"), json!({ "@id": "x" })),
            "must point to a concept of the file, not x",
        ),
        (
            &edited(&format!("{relation}/fields/source"), 1.into()),
            "must point to a concept",
        ),
        (
            &edited(
                &format!("{relation}/fields/type"),
                json!({ "@id": *uuid(3, 0) }),
            ),
            "must point to a relation-type",
        ),
        (&twice, "is there twice"),
    ] {
        let shown: String = file.chars().take(80).collect();
        let error = nesso.run("import.json", json!({ "file": file }));
        let error = error.expect_err(&shown);
        assert!(error.message.contains(problem), "{problem}: {error}");
        assert_eq!(described(&nesso), Vec::<String>::new());
    }
    let mut without = open(&["export", "import", "review"]);
    let error = without.import(&file).unwrap_err();
    assert_eq!(
        error.reason.as_deref(),
        Some(
            "The file has records of plugins that aren't here: maps. Add them, then import it again"
        )
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    #[test]
    fn what_is_exported_comes_back_the_same(
        (salt, [groups, projects, kinds], relations, members, answers, order) in (
            0..1000usize,
            [0..3usize, 1..4usize, 0..4usize],
            vec((0..8usize, 0..8usize, option::of(0..4usize)), 0..20),
            vec((0..4usize, 0..8usize), 0..20),
            vec((0..8usize, -10_000_000_000_000..10_000_000_000_000i64), 0..10),
            option::of(-1e6..1e6f64),
        )
    ) {
        let name = |n: usize| text(&format!("\"{salt}\" é\u{2028}\\ {n}"));
        let to = |kind, n| Value::Ref(uuid(kind, n));
        let mut operations = Vec::new();
        for n in 0..groups {
            operations.push(create("group", uuid(1, n), [("name", name(n))]));
        }
        for n in 0..projects {
            let mut fields = vec![("name", name(n)), ("pinned", Value::Bool(n % 2 == 0))];
            fields.extend((groups > 0).then(|| ("group", to(1, n % groups.max(1)))));
            fields.extend(order.map(|order| ("order", Value::Number(order))));
            operations.push(Operation::Create {
                type_name: "project".into(),
                id: Some(uuid(2, n)),
                fields: fields.into_iter().map(|(name, value)| (name.into(), value)).collect(),
            });
        }
        for n in 0..8 {
            operations.push(create("concept", uuid(3, n), [("name", name(n)), ("note", name(n + 9))]));
        }
        for n in 0..kinds {
            operations.push(create("relation-type", uuid(4, n), [("name", name(n))]));
        }
        let relations: BTreeSet<_> = relations.into_iter().filter(|(a, b, _)| a != b)
            .map(|(a, b, kind)| (a, b, kind.filter(|&kind| kind < kinds))).collect();
        for (n, (a, b, kind)) in relations.into_iter().enumerate() {
            let mut fields: Fields = [("source".into(), to(3, a)), ("target".into(), to(3, b))].into();
            fields.extend(kind.map(|kind| ("type".into(), to(4, kind))));
            operations.push(Operation::Create { type_name: "relation".into(), id: Some(uuid(5, n)), fields });
        }
        let members: BTreeSet<_> = members.into_iter().map(|(p, c)| (p % projects, c)).collect();
        for (p, c) in members {
            let id: Id = format!("membership:{}:{}", uuid(2, p), uuid(3, c)).into();
            operations.push(create("membership", id.clone(), [("project", to(2, p)), ("concept", to(3, c))]));
            let place = [("membership", Value::Ref(id.clone())), ("x", Value::Number(c as f64 / 3.0)), ("y", Value::Number(-0.1))];
            operations.push(create("maps.node", format!("maps.node:{id}").into(), place));
        }
        for (n, (c, at)) in answers.into_iter().enumerate() {
            let fields = [("concept", to(3, c)), ("at", Value::Date(at)), ("rating", Value::Number(1.0 + n as f64))];
            operations.push(create("review.answer", uuid(6, n), fields));
        }
        let mut from = open(&ALL);
        apply(&mut from.storage, operations).unwrap();
        let file = from.export(json!({ "include-personal": true }));
        let mut to = open(&ALL);
        to.import(&file).unwrap();
        prop_assert_eq!(described(&to), described(&from));
        // Any project is a file that can be imported.
        let file = from.export(json!({ "project": *uuid(2, 0), "include-personal": true }));
        to.import(&file).unwrap();
    }
}

#[test]
fn a_picture_has_only_a_name() {
    let mut manifest = manifest();
    manifest["commands"] = json!({ "draw": {
        "label": "Draw", "params": { "name": "text" }, "returns": "picture"
    } });
    let mut nesso = Nesso::new();
    let code = "exports.commands = { draw: ({ name }) => ({ [name]: 'Sky: 1/2' }) }";
    nesso.add(&manifest, code).unwrap();
    let mut draw = |name| nesso.run("tally.draw", json!({ "name": name }));
    assert_eq!(draw("name"), Ok(json!({ "name": "Sky: 1/2" })));
    let error = draw("title").unwrap_err();
    assert!(error.message.contains("name of a picture"), "{error}");
}

/// A plugin that does the same in a command that returns a file, in one that takes it, in one
/// without, and in a view.
fn with_everywhere(code: &str) -> Nesso {
    let mut manifest = manifest();
    manifest["commands"] = json!({
        "file": { "label": "File", "returns": "file" },
        "open": { "label": "Open", "params": { "text": { "type": "file", "extensions": ["txt"] } } },
        "plain": { "label": "Plain" },
    });
    manifest["views"] = json!({ "slow": { "label": "Slow" } });
    let code = format!(
        r#"const nesso = require("nesso");
        const run = () => {{ {code} }};
        module.exports = {{ commands: {{ file: run, open: run, plain: run }}, views: {{ slow: run }} }};"#
    );
    let mut nesso = Nesso::new();
    nesso.add(&manifest, &code).unwrap();
    nesso
}

/// It would never end, if any of the others had the time of a command with a file.
#[test]
fn only_a_command_with_a_file_has_more_time() {
    let mut nesso = with_everywhere(
        r#"const forever = nesso.list("project").length > 0;
        // Without the functions of nesso, whose time doesn't count.
        for (const start = Date.now(); forever || Date.now() - start < 400; ) {}
        return { name: "all.txt", contents: "" };"#,
    );
    nesso.plugins.file_limits.time = Duration::from_secs(3600);
    nesso.run("tally.file", json!({})).unwrap();
    nesso.run("tally.open", json!({ "text": "" })).unwrap();

    nesso.run("project.create", json!({ "name": "" })).unwrap();
    let error = nesso.run("tally.plain", json!({})).unwrap_err();
    assert!(error.message.contains("too long"), "{error}");
    let (plugins, storage) = (&nesso.plugins, &nesso.storage);
    let drawn = plugins.draw::<Nesso>("tally.views.slow", &Context::default(), false, storage);
    let problem = drawn.err().unwrap();
    assert!(problem.contains("ran longer than"), "{problem}");
}

#[test]
fn only_a_command_with_a_file_has_more_memory() {
    let mut nesso = with_everywhere(
        r#"const forever = nesso.list("project").length > 0;
        if (forever) nesso.run("project.create", { name: "Lost" });
        const all = [];
        for (let mb = 0; forever || mb < 100; mb++) all.push(new Uint8Array(1 << 20));
        return { name: "all.txt", contents: "" };"#,
    );
    nesso.run("tally.file", json!({})).unwrap();
    nesso.run("tally.open", json!({ "text": "" })).unwrap();
    let error = nesso.run("tally.plain", json!({})).unwrap_err();
    assert!(error.message.contains("too much memory"), "{error}");
    let (plugins, storage) = (&nesso.plugins, &nesso.storage);
    let drawn = plugins.draw::<Nesso>("tally.views.slow", &Context::default(), false, storage);
    let problem = drawn.err().unwrap();
    assert!(problem.contains("memory"), "{problem}");

    nesso.run("project.create", json!({ "name": "" })).unwrap();
    let before = described(&nesso);
    let error = nesso.run("tally.file", json!({})).unwrap_err();
    assert!(error.message.contains("too much memory"), "{error}");
    assert_eq!(described(&nesso), before);
}

#[test]
fn too_much_for_one_file_says_what_to_do() {
    // Each quote takes two characters in the file, and four when the answer is written as JSON.
    // The first is too long only then, and the second already in the file.
    for quotes in [5 << 20, 9 << 20] {
        let mut nesso = open(&ALL);
        let fields = [("name", text("")), ("note", text(&"\"".repeat(quotes)))];
        let concept = create("concept", uuid(3, 0), fields);
        apply(&mut nesso.storage, vec![concept]).unwrap();
        let error = nesso.run("export.json", json!({})).unwrap_err();
        assert_eq!(error.code, ErrorCode::FileTooLong, "{error}");
    }
}

#[test]
fn a_command_with_a_file_that_never_ends_changes_nothing() {
    let code = r#"nesso.run("project.create", { name: "Lost" }); while (true) {}"#;
    let mut nesso = with_everywhere(code);
    nesso.plugins.file_limits.time = LIMITS.time;
    let before = nesso.records();
    let error = nesso.run("tally.file", json!({})).unwrap_err();
    assert!(error.message.contains("too long"), "{error}");
    assert_eq!(nesso.records(), before);
    // The plugin itself wasn't running, so it keeps its variables.
    assert_eq!(nesso.plugins.restarts(), 0);
}
