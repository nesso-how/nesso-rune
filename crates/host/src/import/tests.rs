use super::*;
use crate::storage::tests::{Folder, content};
use nesso_core::{Author, Document, ErrorCode as Core, Permissions};
use serde_json::json;

const PART_OF: &str = "urn:uuid:6e17da14-65d3-5752-a73b-c9be499e7dc1";
const LINKS_TO: &str = "urn:uuid:c7aeeb73-f438-5bc6-a02b-87c06755a15d";

/// Three concepts on two maps, one of them on both, and one on no map.
fn backup() -> Json {
    let style = json!({ "x": 12.5, "y": -3 });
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
                            { "id": "urn:c:sun", "position": style, "color": "sand" },
                            { "id": "urn:c:leaf", "position": style, "bold": true },
                          ],
                          "relationBends": [{ "source": "urn:c:sun", "predicate": "urn:t:1",
                                              "target": "urn:c:leaf", "bend": 8 }] },
                        { "id": "m2", "name": "Plants", "members": [
                            { "id": "urn:c:leaf", "position": style },
                            { "id": "urn:c:tree", "position": style },
                        ] },
                    ],
                },
                "view": {},
            },
            "preferences": { "version": 8, "preferences": { "locale": "it" } },
            "plugin-storage": null,
        },
    })
}

fn read_json(folder: &Folder, backup: &Json) -> Result<Import, Error> {
    let file = folder.0.join("backup.json");
    fs::write(&file, backup.to_string()).unwrap();
    read(&file)
}

fn person() -> Caller {
    Caller {
        author: Author::Person,
        permissions: Permissions::All,
    }
}

/// Every record as text, with names in place of ids, in order.
fn describe(document: &Document) -> Vec<String> {
    let name = |id: &Id| match document.get(id).unwrap().fields.get("name") {
        Some(Value::Text(name)) => name.to_string(),
        name => panic!("{name:?}"),
    };
    let records = content(document).0;
    let mut lines: Vec<_> = records
        .iter()
        .map(|record| {
            let fields = record.fields.iter().map(|(field, value)| match value {
                // It depends on what was there before; the order has its own test.
                Value::Number(_) if &**field == "order" => String::new(),
                Value::Ref(id) => format!(" {field}={}", name(id)),
                Value::Text(text) => format!(" {field}={text}"),
                Value::Bool(value) => format!(" {field}={value}"),
                value => panic!("{value:?}"),
            });
            format!("{}{}", record.type_name, fields.collect::<String>())
        })
        .collect();
    lines.sort();
    lines
}

const IMPORTED: [&str; 17] = [
    "concept name=Leaf",
    "concept name=Moss",
    "concept name=Sun note=A **star**",
    "concept name=Tree",
    "group name=Biology",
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
];

#[test]
fn a_backup_becomes_projects_in_one_undo_step() {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
    let import = read_json(&folder, &backup()).unwrap();
    assert_eq!(import.date, 1_797_930_900_250);
    let counts = [
        import.groups,
        import.projects,
        import.concepts,
        import.relations,
    ];
    assert_eq!(counts, [1, 2, 4, 3]);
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
    let mut storage = folder.open().unwrap();
    for _ in 0..2 {
        let import = read_json(&folder, &backup()).unwrap();
        storage.import(import, &person()).unwrap();
    }
    let mut twice: Vec<_> = IMPORTED[..14].iter().flat_map(|line| [*line; 2]).collect();
    twice.extend(&IMPORTED[14..]);
    assert_eq!(describe(storage.document()), twice);
}

#[test]
fn groups_and_projects_keep_their_order_after_what_was_there() {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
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
        let names = records.iter().map(|record| match &record.fields["name"] {
            Value::Text(name) => name.to_string(),
            name => panic!("{name:?}"),
        });
        names.collect::<Vec<_>>()
    };
    assert_eq!(names("group", None), ["Mine", "Zoology", "Botany"]);
    assert_eq!(names("project", None), ["Mine", "Notes", "Drafts"]);
    let zoology = &crate::ordered(storage.document(), "group")[1].id;
    assert_eq!(names("project", Some(zoology)), ["Whales", "Ants"]);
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
    let mut storage = folder.open().unwrap();
    let import = read_json(&folder, &backup()).unwrap();
    let write = ["concept", "relation", "relation-type", "project", "group"];
    let caller = Caller {
        author: Author::Agent("helper".into()),
        permissions: Permissions::Only {
            read: [].into(),
            write: write.map(Into::into).into(),
        },
    };
    let error = storage.import(import, &caller).unwrap_err();
    assert_eq!(error.code, ErrorCode::Core(Core::PermissionDenied));
    assert!(describe(storage.document()).is_empty());
}

#[test]
fn an_import_leaves_alone_the_lists_it_adds_nothing_to() {
    let folder = Folder::new();
    let mut storage = folder.open().unwrap();
    // Numbering it, to put others after it, would be a change.
    let id = new_id().unwrap();
    let operation = create("project", id.clone(), named("Mine", None));
    let batch = Batch {
        author: Author::Person,
        command: "test".into(),
        operations: vec![operation],
    };
    storage.apply(batch, &Permissions::All).unwrap();
    let mut backup = backup();
    backup["records"]["document"]["graph"] = Json::Null;
    backup["records"]["document"]["workspace"] = Json::Null;
    let import = read_json(&folder, &backup).unwrap();
    assert_eq!((import.projects, import.concepts), (0, 0));
    storage.import(import, &person()).unwrap();
    assert_eq!(&*storage.document().next_undo().unwrap().command, "test");

    let graph = json!({ "schemaVersion": 4, "@graph": [] });
    backup["records"]["document"]["graph"] = graph;
    backup["records"]["document"]["workspace"] = json!({
        "mapGroups": [{ "id": "g", "name": "Biology" }],
        "pinnedMapIds": [],
        "maps": [{ "id": "m", "name": "Cells", "groupId": "g", "members": [] }],
    });
    let import = read_json(&folder, &backup).unwrap();
    storage.import(import, &person()).unwrap();
    let mine = storage.document().get(&id).unwrap();
    assert_eq!(mine.fields, named("Mine", None));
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
