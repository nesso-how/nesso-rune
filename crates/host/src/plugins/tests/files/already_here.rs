//! What Import does with what is already here.

use super::*;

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

/// The file comes from this same document, where only the second of two concepts that look the same
/// is in the project.
#[test]
fn of_two_concepts_alike_the_one_of_the_file_is_used() {
    let mut nesso = open(&ALL);
    let [first, second, other, project] = [uuid(3, 0), uuid(3, 1), uuid(3, 2), uuid(2, 0)];
    let to = |id: &Id| Value::Ref(id.clone());
    let member = |concept: &Id| {
        let id = format!("membership:{project}:{concept}").into();
        let ends = [("project", to(&project)), ("concept", to(concept))];
        create("membership", id, ends)
    };
    let ends = [("source", to(&second)), ("target", to(&other))];
    let operations = vec![
        create("project", project.clone(), [("name", text("Sky"))]),
        create("concept", first.clone(), [("name", text("Intro"))]),
        create("concept", second.clone(), [("name", text("Intro"))]),
        create("concept", other.clone(), [("name", text("Sun"))]),
        member(&second),
        member(&other),
        create("relation", uuid(5, 0), ends),
    ];
    apply(&mut nesso.storage, operations).unwrap();
    let mut file = nesso.export(json!({ "project": *project }));
    nesso.import(&file).unwrap();
    let document = nesso.storage.document();
    let list = |name| document.list(name, &Fields::new()).unwrap();
    assert_eq!(list("relation").len(), 1);
    let members = list("membership");
    assert!(members.iter().all(|it| it.fields["concept"] != to(&first)));
    assert_eq!(members.len(), 4);

    // One that isn't here any more doesn't take the place of the other.
    let all = nesso.export(json!({}));
    let count = |nesso: &Nesso, name| {
        let records = nesso.storage.document().list(name, &Fields::new());
        records.unwrap().len()
    };
    let gone = Operation::Delete { id: first.clone() };
    apply(&mut nesso.storage, vec![gone]).unwrap();
    nesso.import(&all).unwrap();
    assert_eq!(
        (count(&nesso, "concept"), count(&nesso, "relation")),
        (3, 1)
    );

    // Two of the file never become the same one.
    for node in file["@graph"].as_array_mut().unwrap() {
        if node["fields"]["name"] == "Sun" {
            node["fields"]["name"] = "Intro".into();
        }
    }
    nesso.import(&file).unwrap();
    assert_eq!(count(&nesso, "relation"), 2);
}

/// Whatever the order of the file, which is that of the ids.
#[test]
fn records_in_a_chain_are_found_again() {
    let fields = json!({
        "concept": { "ref": "concept" }, "parent": { "ref": "tree.card", "optional": true },
    });
    let manifest = json!({
        "id": "tree",
        "api": "0.1",
        "label": "Tree",
        "types": { "card": { "version": 1, "fields": fields } },
        "read": ["concept"],
    });
    for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
        let mut nesso = open(&["export", "import"]);
        nesso.add(&manifest, "").unwrap();
        let concept = uuid(3, 0);
        let mut operations = vec![create("concept", concept.clone(), [("name", text("Sun"))])];
        let mut parent = None;
        for n in order {
            let mut card = Fields::from([("concept".into(), Value::Ref(concept.clone()))]);
            card.extend(parent.map(|id| ("parent".into(), Value::Ref(id))));
            parent = Some(uuid(7, n));
            operations.push(Operation::Create {
                type_name: "tree.card".into(),
                id: parent.clone(),
                fields: card,
            });
        }
        apply(&mut nesso.storage, operations).unwrap();
        let before = described(&nesso);
        let file = nesso.export(json!({}));
        nesso.import(&file).unwrap();
        assert_eq!(described(&nesso), before, "{order:?}");
    }
}

/// Records with more than one reference, which can also come back to them.
#[test]
fn records_that_depend_on_each_other_come_in() {
    let manifest = json!({
        "id": "log",
        "api": "0.1",
        "label": "Log",
        "types": {
            "session": { "version": 1, "personal": true, "fields": {
                "concept": { "ref": "concept" }, "n": "number",
                "last": { "ref": "log.step", "optional": true },
            } },
            "step": { "version": 1, "personal": true, "fields": { "session": { "ref": "log.session" } } },
            "day": { "version": 1, "key": ["concept"], "fields": {
                "concept": { "ref": "concept" }, "with": { "ref": "concept" },
                "last": { "ref": "log.mark", "optional": true },
            } },
            "mark": { "version": 1, "key": ["day"], "fields": { "day": { "ref": "log.day" } } },
            "card": { "version": 1, "fields": { "concept": { "ref": "concept" } } },
            "score": { "version": 1, "key": ["card"], "fields": { "card": { "ref": "log.card" } } },
        },
        "read": ["concept"],
    });
    let to = |id: &Id| Value::Ref(id.clone());
    let [sun, with] = [uuid(3, 0), uuid(3, 1)];
    let open = |other: Option<&str>| {
        let mut nesso = open(&["export", "import"]);
        nesso.add(&manifest, "").unwrap();
        let Some(other) = other else { return nesso };
        let [session, step] = [uuid(7, 0), uuid(7, 1)];
        let day: Id = format!("log.day:{sun}").into();
        let mark: Id = format!("log.mark:{day}").into();
        let n = Value::Number(other.len() as f64);
        let last = [("concept", to(&sun)), ("n", n), ("last", to(&step))];
        let ends = [
            ("concept", to(&sun)),
            ("with", to(&with)),
            ("last", to(&mark)),
        ];
        let mut operations = vec![
            create("concept", sun.clone(), [("name", text("Sun"))]),
            create("concept", with.clone(), [("name", text(other))]),
            create("log.session", session.clone(), last),
            create("log.step", step, [("session", to(&session))]),
            create("log.day", day.clone(), ends),
            create("log.mark", mark, [("day", to(&day))]),
        ];
        // Two alike, each with its score.
        for n in 0..if other == "Moon" { 2 } else { 1 } {
            let card = uuid(8, n);
            let score = format!("log.score:{card}").into();
            operations.push(create("log.card", card.clone(), [("concept", to(&sun))]));
            operations.push(create("log.score", score, [("card", to(&card))]));
        }
        apply(&mut nesso.storage, operations).unwrap();
        nesso
    };
    let file = open(Some("Moon")).export(json!({ "include-personal": true }));
    for (here, expected) in [
        (None, [2, 1, 1, 1, 1, 2, 2]),
        (Some("Moon"), [2, 1, 1, 1, 1, 2, 2]),
        // The day here stays, though the one of the file is with a concept that wasn't here.
        (Some("Tide"), [3, 1, 1, 1, 1, 2, 2]),
    ] {
        let mut nesso = open(here);
        nesso.import(&file).unwrap();
        let types = [
            "concept",
            "log.session",
            "log.step",
            "log.day",
            "log.mark",
            "log.card",
            "log.score",
        ];
        let counts = types.map(|name| {
            let records = nesso.storage.document().list(name, &Fields::new());
            records.unwrap().len()
        });
        assert_eq!(counts, expected, "{here:?}");
    }
}
