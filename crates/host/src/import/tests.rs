use super::*;
use crate::{
    Plugins, Sources,
    commands::tests::agent,
    person,
    storage::tests::{Folder, content},
};
use nesso_core::{Document, ErrorCode as Core, Fields};
use rune_psychoscript::ScriptOptions;
use serde_json::json;

const PART_OF: &str = "urn:uuid:6e17da14-65d3-5752-a73b-c9be499e7dc1";
const LINKS_TO: &str = "urn:uuid:c7aeeb73-f438-5bc6-a02b-87c06755a15d";

/// Three concepts on two maps, one of them on both, and one on no map.
fn backup() -> Json {
    let at = |x: f64, y: f64| json!({ "x": x, "y": y });
    let bend = |source, predicate, target, bend: f64| json!({ "source": source, "predicate": predicate, "target": target, "bend": bend });
    json!({
        "format": "nesso-backup",
        "version": 2,
        "createdAt": "2026-12-22T09:15:00.250Z",
        "appVersion": "1.0.0",
        "records": {
            "document": {
                "version": 13,
                "documentId": "urn:uuid:document",
                "graph": { "schemaVersion": 4, "@context": {}, "@graph": [
                    { "@id": PART_OF, "@type": "rdf:Property", "rdfs:label": "partOf" },
                    { "@id": LINKS_TO, "@type": "rdf:Property", "rdfs:label": "linksTo" },
                    { "@id": "urn:t:1", "@type": "rdf:Property", "rdfs:label": "Feeds" },
                    { "@id": "urn:t:2", "@type": "rdf:Property", "rdfs:label": " feeds" },
                    { "@id": "urn:t:3", "@type": "rdf:Property", "rdfs:label": "unused" },
                    { "@id": "urn:c:sun", "rdfs:label": "Sun", "rdfs:comment": "A **star**",
                      "urn:t:1": [{ "@id": "urn:c:leaf" }],
                      "urn:t:2": [{ "@id": "urn:c:leaf" }, { "@id": "urn:c:sun" }] },
                    { "@id": "urn:c:leaf", "rdfs:label": "Leaf",
                      PART_OF: [{ "@id": "urn:c:tree" }], LINKS_TO: [{ "@id": "urn:c:sun" }] },
                    { "@id": "urn:c:tree", "rdfs:label": "Tree" },
                    { "@id": "urn:c:moss", "rdfs:label": "Moss" },
                ] },
                "workspace": {
                    "mapGroups": [{ "id": "g", "name": "Biology" }],
                    "pinnedMapIds": ["m2"],
                    "maps": [
                        { "id": "m1", "name": "Light", "notes": "Start here", "groupId": "g",
                          "members": [
                            { "id": "urn:c:sun", "position": at(12.5, -3.0), "color": "sand" },
                            { "id": "urn:c:leaf", "position": at(300.0, 40.0), "bold": true },
                          ],
                          // The first two are of relations that become one.
                          "relationBends": [
                            bend("urn:c:sun", "urn:t:1", "urn:c:leaf", 0.25),
                            bend("urn:c:sun", "urn:t:2", "urn:c:leaf", 0.75),
                            bend("urn:c:leaf", LINKS_TO, "urn:c:sun", -0.5),
                          ] },
                        { "id": "m2", "name": "Plants", "members": [
                            { "id": "urn:c:leaf", "position": at(-80.0, 0.0) },
                            { "id": "urn:c:tree", "position": at(0.0, 90.0) },
                        ] },
                    ],
                },
                "view": {},
            },
            "preferences": { "version": 8, "preferences": { "locale": "it" } },
            "plugin-storage": { "version": 4, "documentId": "urn:uuid:document", "plugins": [
                { "pluginId": "@nesso-how/notes", "local": false, "revision": 1, "records": [
                    { "key": "text", "value": "Not read" },
                ] },
                { "pluginId": "@nesso-how/review", "local": false, "revision": 3, "records": [
                    { "key": "progress", "scope": { "kind": "concept", "id": "urn:c:sun" },
                      "value": { "version": 2, "model": "FSRS-7", "card": {}, "logs": [
                        { "rating": 1, "reviewTime": "2026-12-20T08:00:00.500Z" },
                        { "rating": 3, "reviewTime": "2026-12-20T08:10:00.000Z" },
                      ] } },
                    { "key": "progress", "scope": { "kind": "concept", "id": "urn:c:deleted" },
                      "value": { "version": 2, "model": "FSRS-7", "card": {}, "logs": [
                        { "rating": 4, "reviewTime": "2026-12-20T08:00:00.000Z" },
                      ] } },
                ] },
            ] },
        },
    })
}

fn read_json(folder: &Folder, backup: &Json) -> Result<Import, Error> {
    let file = folder.0.join("backup.json");
    fs::write(&file, backup.to_string()).unwrap();
    read(&file)
}

/// A new document with the plugins that an import writes for.
fn open(folder: &Folder) -> Storage {
    let mut storage = folder.open().unwrap();
    let mut plugins = Plugins::new(ScriptOptions::new(), |_, _, _, _| {}, "en", || 0);
    for name in ["maps", "review"] {
        let files = format!("{}/../../plugins/{name}", env!("CARGO_MANIFEST_DIR"));
        let files = Sources::from_dir(files).unwrap();
        plugins.enable(files, &mut storage).unwrap();
    }
    storage
}

/// Every record as text, with names in place of ids, in order.
fn describe(document: &Document) -> Vec<String> {
    let text = |id: &Id| document.get(id).unwrap().text("name").map(str::to_owned);
    let name = |id: &Id| {
        text(id).unwrap_or_else(|| {
            let record = document.get(id).unwrap();
            let ends = ["source", "concept", "target", "project"];
            let ends = ends.iter().filter_map(|end| text(record.reference(end)?));
            ends.collect::<Vec<_>>().join("/")
        })
    };
    let mut records = content(document).0;
    for type_name in ["maps.node", "maps.curve", "review.answer"] {
        records.extend(document.list(type_name, &Fields::new()).unwrap_or_default());
    }
    let mut lines: Vec<_> = records
        .iter()
        .map(|record| {
            let fields = record.fields.iter().map(|(field, value)| match value {
                // It depends on what was there before; the order has its own test.
                Value::Number(_) if &**field == "order" => String::new(),
                Value::Ref(id) => format!(" {field}={}", name(id)),
                Value::Text(text) => format!(" {field}={text}"),
                Value::Bool(value) => format!(" {field}={value}"),
                Value::Number(value) => format!(" {field}={value}"),
                Value::Date(date) => format!(" {field}={date}"),
            });
            format!("{}{}", record.type_name, fields.collect::<String>())
        })
        .collect();
    lines.sort();
    lines
}

const IMPORTED: [&str; 25] = [
    "concept name=Leaf",
    "concept name=Moss",
    "concept name=Sun note=A **star**",
    "concept name=Tree",
    "group name=Biology",
    "maps.curve bend=-0.5 project=Light relation=Leaf/Sun source=Leaf/Light target=Sun/Light",
    "maps.curve bend=0.25 project=Light relation=Sun/Leaf source=Sun/Light target=Leaf/Light",
    "maps.node bold=true membership=Leaf/Light x=300 y=40",
    "maps.node color=sand membership=Sun/Light x=12.5 y=-3",
    "maps.node membership=Leaf/Plants x=-80 y=0",
    "maps.node membership=Tree/Plants x=0 y=90",
    "membership concept=Leaf project=Light",
    "membership concept=Leaf project=Plants",
    "membership concept=Sun project=Light",
    "membership concept=Tree project=Plants",
    "project group=Biology name=Light note=Start here",
    "project name=Plants pinned=true",
    "relation source=Leaf target=Sun",
    "relation source=Leaf target=Tree type=è parte di",
    "relation source=Sun target=Leaf type=Feeds",
    "relation-type name=Feeds",
    "relation-type name=unused",
    "relation-type name=è parte di",
    "review.answer at=1797753600500 concept=Sun rating=1",
    "review.answer at=1797754200000 concept=Sun rating=3",
];

#[test]
fn a_backup_becomes_projects_in_one_undo_step() {
    let folder = Folder::new();
    let mut storage = open(&folder);
    let import = read_json(&folder, &backup()).unwrap();
    assert_eq!(import.date, 1_797_930_900_250);
    let counts = [
        import.groups,
        import.projects,
        import.concepts,
        import.relations,
        import.ratings,
    ];
    assert_eq!(counts, [1, 2, 4, 3, 2]);
    assert_eq!((import.self_relations, import.identical_relations), (1, 1));

    storage.import(import, &person()).unwrap();
    assert_eq!(describe(storage.document()), IMPORTED);
    let undone = storage.run("history.undo", json!({}), &person()).unwrap();
    assert_eq!(undone, json!({ "command": "import", "author": "person" }));
    assert!(describe(storage.document()).is_empty());
}

#[test]
fn importing_again_adds_copies_but_reuses_relation_types() {
    let folder = Folder::new();
    let mut storage = open(&folder);
    for _ in 0..2 {
        let import = read_json(&folder, &backup()).unwrap();
        storage.import(import, &person()).unwrap();
    }
    let times = |line: &str| {
        if line.starts_with("relation-type") {
            1
        } else {
            2
        }
    };
    let twice = IMPORTED.iter().flat_map(|line| vec![*line; times(line)]);
    let twice: Vec<_> = twice.collect();
    assert_eq!(describe(storage.document()), twice);
}

#[test]
fn a_place_or_a_bend_that_is_not_valid_is_left_out() {
    let folder = Folder::new();
    // Where it is, a value, and the start of the only record that it leaves out.
    let (sun, bend) = ("maps.node color=sand", "maps.curve bend=-0.5");
    for (path, value, missing) in [
        ("members/0/position", Json::Null, sun),
        ("members/0/position/x", json!("left"), sun),
        ("members/0/position/y", json!(1e300), sun),
        ("relationBends/2/bend", Json::Null, bend),
        ("relationBends/2/bend", json!(-1e300), bend),
        ("relationBends/2/predicate", json!("urn:t:9"), bend),
        ("relationBends/2/predicate", json!("urn:t:3"), bend),
        ("relationBends/2/target", json!("urn:c:leaf"), bend),
        ("relationBends/2/target", json!("urn:c:9"), bend),
        // The relation is there, but not on this map.
        (
            "relationBends/2",
            json!({ "source": "urn:c:leaf", "predicate": PART_OF, "target": "urn:c:tree", "bend": 1 }),
            bend,
        ),
    ] {
        let mut backup = backup();
        let map = "/records/document/workspace/maps/0";
        *backup.pointer_mut(&format!("{map}/{path}")).unwrap() = value.clone();
        let import = read_json(&folder, &backup).unwrap();
        let document = Folder::new();
        let mut storage = open(&document);
        storage.import(import, &person()).unwrap();
        let mut rest = IMPORTED.to_vec();
        rest.retain(|line| !line.starts_with(missing));
        assert_eq!(describe(storage.document()), rest, "{path} {value}");
    }
}

#[test]
fn a_color_or_a_style_is_kept_only_if_it_is_valid() {
    let folder = Folder::new();
    for (name, value, is_valid) in [
        ("color", json!("lavender"), true),
        ("color", json!("#FFd400"), true),
        ("color", json!("gold"), false),
        ("color", json!("primary"), false),
        ("color", json!("ffd400"), false),
        ("color", json!("#fd0"), false),
        ("color", json!("#ffd40g"), false),
        ("color", json!("#ffd€"), false),
        ("color", json!("#ffd400ff"), false),
        ("color", json!(7), false),
        ("bold", json!(true), true),
        ("italic", json!(true), true),
        ("strikethrough", json!(true), true),
        ("strikethrough", json!("yes"), false),
        ("italic", Json::Null, false),
    ] {
        let mut backup = backup();
        let tree = "/records/document/workspace/maps/1/members/1";
        backup.pointer_mut(tree).unwrap()[name] = value.clone();
        let import = read_json(&folder, &backup).unwrap();
        let document = Folder::new();
        let mut storage = open(&document);
        storage.import(import, &person()).unwrap();
        let place = Fields::from([("y".into(), Value::Number(90.0))]);
        let nodes = storage.document().list("maps.node", &place).unwrap();
        let expected = match &value {
            _ if !is_valid => None,
            Json::String(text) => Some(Value::Text(text.as_str().into())),
            value => value.as_bool().map(Value::Bool),
        };
        assert_eq!(
            nodes[0].fields.get(name),
            expected.as_ref(),
            "{name} {value}"
        );
    }
}

#[test]
fn without_the_plugins_nothing_is_imported() {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
    let import = read_json(&folder, &backup()).unwrap();
    let error = storage.import(import, &person()).unwrap_err();
    assert_eq!(error.code, ErrorCode::Core(Core::UnknownRecordType));
    assert!(describe(storage.document()).is_empty());
}

#[test]
fn groups_and_projects_keep_their_order_after_what_was_there() {
    let folder = Folder::new();
    let mut storage = open(&folder);
    for command in ["group.create", "project.create"] {
        let params = json!({ "name": "Mine" });
        storage.run(command, params, &person()).unwrap();
    }
    let mut backup = backup();
    let workspace = &mut backup["records"]["document"]["workspace"];
    workspace["mapGroups"] =
        json!([{ "id": "g", "name": "Zoology" }, { "id": "h", "name": "Botany" }]);
    workspace["maps"] = json!([
        { "id": "m1", "name": "Whales", "groupId": "g", "members": [] },
        { "id": "m2", "name": "Notes", "members": [] },
        { "id": "m3", "name": "Ants", "groupId": "g", "members": [] },
        { "id": "m4", "name": "Drafts", "members": [] },
    ]);
    let import = read_json(&folder, &backup).unwrap();
    storage.import(import, &person()).unwrap();
    let names = |type_name, group: Option<&Id>| {
        let mut records = crate::ordered(storage.document(), type_name);
        records.retain(|record| record.reference("group") == group);
        let names = records.iter().map(|record| record.text("name").unwrap());
        names.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(names("group", None), "Mine Zoology Botany");
    assert_eq!(names("project", None), "Mine Notes Drafts");
    let zoology = &crate::ordered(storage.document(), "group")[1].id;
    assert_eq!(names("project", Some(zoology)), "Whales Ants");
}

#[test]
fn built_in_types_have_the_name_that_was_shown() {
    let shown = |name, language| shown_name(PART_OF, name, language);
    assert_eq!(shown("partOf", None), "is part of");
    assert_eq!(shown("partOf", Some("zh-CN")), "属于");
    assert_eq!(shown("belongs to", Some("it")), "belongs to");
    assert_eq!(shown_name("urn:t:1", "partOf", Some("it")), "partOf");
}

#[test]
fn an_import_needs_permission_for_all_it_writes() {
    let folder = Folder::new();
    let mut storage = open(&folder);
    let all = [
        "concept",
        "group",
        "maps.curve",
        "maps.node",
        "membership",
        "project",
        "relation",
        "relation-type",
        "review.answer",
    ];
    for missing in all {
        let import = read_json(&folder, &backup()).unwrap();
        let write: Vec<_> = all.into_iter().filter(|name| *name != missing).collect();
        let error = storage.import(import, &agent("helper", &all, &write));
        let error = error.unwrap_err();
        assert_eq!(
            error.code,
            ErrorCode::Core(Core::PermissionDenied),
            "{missing}"
        );
        assert!(describe(storage.document()).is_empty());
    }
}

#[test]
fn a_backup_from_before_the_first_concept_changes_nothing() {
    let folder = Folder::new();
    let mut storage = open(&folder);
    let mut backup = backup();
    backup["records"]["document"]["graph"] = Json::Null;
    backup["records"]["document"]["workspace"] = Json::Null;
    let import = read_json(&folder, &backup).unwrap();
    assert_eq!((import.projects, import.concepts), (0, 0));
    storage.import(import, &person()).unwrap();
    assert!(storage.document().next_undo().is_none());
}

#[test]
fn a_backup_that_cannot_be_read_says_why() {
    use ErrorCode::{Damaged, NewerFormat, OlderFormat};
    let folder = Folder::new();
    let cases = [
        ("/format", json!("other"), Damaged),
        ("/createdAt", json!("yesterday"), Damaged),
        ("/version", json!(1), OlderFormat),
        ("/version", json!(3), NewerFormat),
        ("/records/document/version", json!(12), OlderFormat),
        ("/records/document/version", json!(14), NewerFormat),
        ("/records/document/version", Json::Null, Damaged),
        ("/records/document/graph", Json::Null, Damaged),
        (
            "/records/document/graph/schemaVersion",
            json!(3),
            OlderFormat,
        ),
        // An unknown entry, a missing type, a missing target, and a concept there twice.
        (
            "/records/document/graph/@graph/0/@type",
            json!("Map"),
            Damaged,
        ),
        (
            "/records/document/graph/@graph/2/@id",
            json!("urn:t:9"),
            Damaged,
        ),
        (
            "/records/document/graph/@graph/7/@id",
            json!("urn:c:9"),
            Damaged,
        ),
        (
            "/records/document/graph/@graph/8/@id",
            json!("urn:c:sun"),
            Damaged,
        ),
        (
            "/records/document/graph/@graph/8/rdfs:label",
            json!(1),
            Damaged,
        ),
        ("/records/document/workspace", Json::Null, Damaged),
        (
            "/records/document/workspace/maps/0/groupId",
            json!("h"),
            Damaged,
        ),
        (
            "/records/document/workspace/maps/1/id",
            json!("m1"),
            Damaged,
        ),
        (
            "/records/document/workspace/maps/0/members/0/id",
            json!("urn:c:9"),
            Damaged,
        ),
        (
            "/records/document/graph/@graph/4/@id",
            json!(PART_OF),
            Damaged,
        ),
        ("/records/plugin-storage/version", json!(3), OlderFormat),
        ("/records/plugin-storage/version", json!(5), NewerFormat),
        (
            "/records/plugin-storage/plugins/1/records/0/value/logs/0/rating",
            json!(0),
            Damaged,
        ),
        (
            "/records/plugin-storage/plugins/1/records/0/value/logs/0/reviewTime",
            json!("yesterday"),
            Damaged,
        ),
    ];
    for (path, value, code) in cases {
        let mut backup = backup();
        *backup.pointer_mut(path).unwrap() = value.clone();
        let error = read_json(&folder, &backup).unwrap_err();
        assert_eq!(error.code, code, "{path} {value}: {error}");
    }
    let mut missing = backup();
    let document = missing.pointer_mut("/records/document").unwrap();
    document.as_object_mut().unwrap().remove("workspace");
    assert_eq!(read_json(&folder, &missing).unwrap_err().code, Damaged);

    let file = folder.0.join("backup.json");
    let text = backup().to_string();
    fs::write(&file, &text[..text.len() / 2]).unwrap();
    assert_eq!(read(&file).unwrap_err().code, Damaged);
}

#[test]
fn the_latest_backup_is_found_where_the_previous_nesso_keeps_them() {
    let folder = Folder::new();
    let previous = folder.0.join("previous");
    let write = |path: &Path, text: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    assert_eq!(latest(&previous).unwrap(), None);

    let newest = "nesso-auto-2026-12-22T09-15-00-000Z-b.json";
    let names = ["nesso-auto-2026-12-21T10-00-00-000Z-c.json", newest];
    let others = ["nesso-auto-2026-12-23T09-15-00-000Z-a.json.tmp", "z.json"];
    for name in names.into_iter().chain(others) {
        write(&previous.join("backups").join(name), "");
    }
    let not_a_file = "nesso-auto-2026-12-24T09-15-00-000Z-d.json";
    fs::create_dir(previous.join("backups").join(not_a_file)).unwrap();
    let settings = previous.join("automatic-backups.json");
    write(&settings, r#"{ "version": 1 }"#);
    let expected = previous.join("backups").join(newest);
    assert_eq!(latest(&previous).unwrap(), Some(expected));

    // In a folder the person chose, never the older ones left in the usual place.
    let chosen = folder.0.join("chosen");
    write(
        &settings,
        &json!({ "version": 1, "directory": chosen }).to_string(),
    );
    write(&previous.join(".nesso-data-id"), "one");
    assert_eq!(latest(&previous).unwrap_err().code, ErrorCode::Disk);
    let first = chosen.join("nesso-one").join(names[0]);
    write(&first, "");
    assert_eq!(latest(&previous).unwrap(), Some(first));
    write(
        &previous.join("data-location.json"),
        r#"{ "identity": "two" }"#,
    );
    let second = chosen.join("nesso-two").join(names[0]);
    write(&second, "");
    assert_eq!(latest(&previous).unwrap(), Some(second));

    write(&settings, "{");
    assert_eq!(latest(&previous).unwrap_err().code, ErrorCode::Damaged);
}

#[test]
fn a_name_over_the_limit_is_imported_whole() {
    let folder = Folder::new();
    let mut storage = open(&folder);
    let long = "a".repeat(100);
    let mut backup = backup();
    let document = &mut backup["records"]["document"];
    document["graph"]["@graph"][2]["rdfs:label"] = json!(long);
    document["graph"]["@graph"][8]["rdfs:label"] = json!(long);
    document["workspace"]["maps"][1]["name"] = json!(long);
    let import = read_json(&folder, &backup).unwrap();
    storage.import(import, &person()).unwrap();
    for type_name in ["concept", "project", "relation-type"] {
        let all = storage.document().list(type_name, &Fields::new()).unwrap();
        let named = all.iter().any(|record| record.text("name") == Some(&*long));
        assert!(named, "{type_name}");
    }
}
