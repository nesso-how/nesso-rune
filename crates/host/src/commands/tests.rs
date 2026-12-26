use super::*;
use crate::storage::tests::{Folder, apply, content, fields, id, text};
use nesso_core::{ErrorCode as Core, Record, Types};
use std::sync::Arc;

pub(crate) struct Nesso {
    pub storage: Storage,
    _folder: Folder,
}

/// One that can edit everything.
pub(crate) fn editor(name: &str) -> Caller {
    Caller {
        author: Author::Agent(name.into()),
        ..person()
    }
}

pub(crate) fn agent(name: &str, read: &[&str], write: &[&str]) -> Caller {
    Caller {
        author: Author::Agent(name.into()),
        permissions: Permissions::Only {
            read: Types::These(read.iter().map(|&name| name.into()).collect()),
            write: Types::These(write.iter().map(|&name| name.into()).collect()),
        },
        visit: None,
    }
}

impl Nesso {
    pub fn new() -> Self {
        let folder = Folder::new();
        Self {
            storage: folder.open().unwrap(),
            _folder: folder,
        }
    }

    pub fn run(&mut self, command: &str, params: Json) -> Json {
        self.storage.run(command, params, &person()).unwrap()
    }

    /// Returns the id of the new record.
    pub fn create(&mut self, command: &str, params: Json) -> String {
        self.run(command, params)["id"].as_str().unwrap().into()
    }

    fn concept(&mut self, name: &str, project: &str) -> String {
        self.create(
            "concept.create",
            json!({ "name": name, "project": project }),
        )
    }

    /// Runs a command that must fail and leave everything as it was.
    pub fn refused(&mut self, command: &str, params: Json, caller: &Caller) -> Error {
        let before = self.records();
        let step = self.last();
        let error = self.storage.run(command, params, caller).unwrap_err();
        assert_eq!(self.records(), before);
        assert_eq!(self.last(), step);
        error
    }

    fn records(&self) -> Vec<Arc<Record>> {
        content(self.storage.document()).0
    }

    /// The command of the last undo step.
    fn last(&self) -> Option<Name> {
        let step = self.storage.document().next_undo();
        step.map(|step| step.command.clone())
    }

    fn has(&self, id: &str) -> bool {
        self.storage.document().get(id).is_some()
    }

    fn list(&self, type_name: &str) -> Vec<Arc<Record>> {
        let document = self.storage.document();
        document.list(type_name, &Fields::new()).unwrap()
    }

    /// The name of a relation's type.
    fn type_name(&self, relation: &str) -> Option<&str> {
        let document = self.storage.document();
        let id = document.get(relation).unwrap().reference("type")?;
        document.get(id).unwrap().text("name")
    }
}

/// The contract: changing a line here breaks plugins and agents.
#[test]
fn commands_and_parameters() {
    let describe = |command: Command| {
        let params = command.params.iter().map(|(name, field)| {
            let kind = match &field.kind {
                FieldKind::Ref(target) => format!("@{target}"),
                FieldKind::Bool => "boolean".into(),
                kind => kind.to_string(),
            };
            let optional = if field.required { "" } else { "?" };
            format!(" {name}{optional}:{kind}")
        });
        format!(
            "{} ({}){}\n",
            command.id,
            command.label,
            params.collect::<String>()
        )
    };
    assert_eq!(
        commands().into_iter().map(describe).collect::<String>(),
        "\
group.create (Create group) id?:text name:text
group.update (Update group) id:@group name?:text
group.delete (Delete group) id:@group
project.create (Create project) group?:@group id?:text name:text note?:text pinned?:boolean
project.update (Update project) id:@project name?:text note?:text pinned?:boolean
project.delete (Delete project) delete-orphans?:boolean id:@project
concept.create (Create concept) id?:text name:text note?:text project?:@project
concept.update (Update concept) id:@concept name?:text note?:text
concept.delete (Delete concept) id:@concept
relation.create (Create relation) id?:text source:@concept target:@concept type?:text
relation.update (Update relation) id:@relation source?:@concept target?:@concept type?:text
relation.delete (Delete relation) id:@relation
concept.accept-note (Accept concept note) id:@concept
project.accept-note (Accept project note) id:@project
group.move (Move group) before?:@group id:@group
project.move (Move project) before?:@project group?:@group id:@project
project.add-concept (Add concept to project) concept:@concept project:@project
project.remove-concept (Remove concept from project) concept:@concept delete-orphans?:boolean project:@project
project.list (List projects)
project.show (Show project) id:@project
history.undo (Undo)
history.redo (Redo)
"
    );
}

#[test]
fn every_command_is_one_undo_step_with_its_name() {
    let mut nesso = Nesso::new();
    let [group, project, a, b, relation] = ['1', '2', '3', '4', '5'].map(id);
    let ends = json!({ "id": *relation, "source": *a, "target": *b, "type": "causes" });
    let place = json!({ "project": *project, "concept": *b });
    let steps = [
        ("group.create", json!({ "id": *group, "name": "Biology" })),
        ("group.update", json!({ "id": *group, "name": "Science" })),
        (
            "project.create",
            json!({ "id": *project, "name": "", "group": *group, "pinned": true }),
        ),
        (
            "project.update",
            json!({ "id": *project, "name": "Cells", "pinned": null }),
        ),
        ("project.move", json!({ "id": *project, "group": null })),
        (
            "concept.create",
            json!({ "id": *a, "name": "Cell", "project": *project }),
        ),
        (
            "concept.create",
            json!({ "id": *b, "name": "Membrane", "note": "Thin" }),
        ),
        ("project.add-concept", place.clone()),
        ("concept.update", json!({ "id": *b, "note": null })),
        ("relation.create", ends),
        (
            "relation.update",
            json!({ "id": *relation, "source": *b, "target": *a, "type": "in" }),
        ),
        ("project.remove-concept", place),
        ("relation.delete", json!({ "id": *relation })),
        ("concept.delete", json!({ "id": *b })),
        (
            "project.delete",
            json!({ "id": *project, "delete-orphans": true }),
        ),
        ("group.delete", json!({ "id": *group })),
    ];
    for (command, params) in steps {
        let before = nesso.records();
        nesso.run(command, params);
        let after = nesso.records();
        assert_ne!(before, after, "{command}");
        let step = json!({ "command": command, "author": "person" });
        assert_eq!(nesso.run("history.undo", json!({})), step);
        assert_eq!(nesso.records(), before, "{command}");
        assert_eq!(nesso.run("history.redo", json!({})), step);
        assert_eq!(nesso.records(), after, "{command}");
    }
    // Only the relation types stay, hidden.
    assert_eq!(nesso.records().len(), nesso.list("relation-type").len());
    assert_eq!(nesso.run("history.redo", json!({})), Json::Null);
}

#[test]
fn several_commands_are_one_undo_step_or_none() {
    let mut nesso = Nesso::new();
    let project = nesso.create("project.create", json!({ "name": "Cells" }));
    let before = nesso.records();
    let mut into_new_group = |project: &str| {
        let name = "project.move-to-new-group";
        nesso.storage.transaction(name, &person(), |commands| {
            let group = commands.run("group.create", json!({ "name": "Biology" }))?;
            assert!(
                commands
                    .document()
                    .get(group["id"].as_str().unwrap())
                    .is_some()
            );
            commands.run(
                "project.move",
                json!({ "id": project, "group": group["id"] }),
            )
        })
    };

    // The group goes too when the project isn't there.
    let error = into_new_group("missing").unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidParameter);
    into_new_group(&project).unwrap();
    assert_eq!(
        nesso.list("project")[0].reference("group"),
        Some(&nesso.list("group")[0].id)
    );
    let step = json!({ "command": "project.move-to-new-group", "author": "person" });
    assert_eq!(nesso.run("history.undo", json!({})), step);
    assert_eq!(nesso.records(), before);

    // Ignoring the error of a command doesn't keep the others.
    let result = nesso.storage.transaction("test", &person(), |commands| {
        commands
            .run("concept.delete", json!({ "id": "missing" }))
            .ok();
        commands.run("group.create", json!({ "name": "" }))
    });
    assert_eq!(result.unwrap_err().code, ErrorCode::InvalidParameter);
    assert_eq!(nesso.records(), before);

    // Undoing in the middle would take back something else, and permissions hold for each command.
    let helper = agent("helper", &[], &["group"]);
    for (command, params, code) in [
        ("history.undo", json!({}), ErrorCode::UnknownCommand),
        (
            "project.delete",
            json!({ "id": project }),
            ErrorCode::Core(Core::PermissionDenied),
        ),
    ] {
        let result = nesso.storage.transaction("test", &helper, |commands| {
            commands.run("group.create", json!({ "name": "" }))?;
            commands.run(command, params)
        });
        assert_eq!(result.unwrap_err().code, code);
        assert_eq!(nesso.records(), before);
    }
}

#[test]
fn new_ids_are_random_uuids() {
    let ids: std::collections::BTreeSet<_> = (0..200).map(|_| new_id().unwrap()).collect();
    assert_eq!(ids.len(), 200);
    for id in ids {
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'4', "{id}");
        assert!(b"89ab".contains(&id.as_bytes()[19]), "{id}");
    }
    let mut nesso = Nesso::new();
    // The core checks the rest of the form.
    nesso.create("concept.create", json!({ "name": "" }));
    let error = nesso.refused(
        "concept.create",
        json!({ "id": "x", "name": "" }),
        &person(),
    );
    assert_eq!(error.code, ErrorCode::Core(Core::InvalidId));
}

#[test]
fn wrong_parameters_say_what_to_do() {
    let mut nesso = Nesso::new();
    let project = nesso.create("project.create", json!({ "name": "Cells" }));
    let missing = id('9');
    for (command, params, message) in [
        (
            "concept.create",
            json!({ "name": "Cell", "colour": "red" }),
            "concept.create: remove colour; the parameters are: id, name, note, project",
        ),
        (
            "concept.create",
            json!({}),
            "concept.create: add name: text",
        ),
        (
            "concept.create",
            json!({ "name": null }),
            "concept.create: add name: text",
        ),
        (
            "concept.create",
            json!({ "name": 3 }),
            "concept.create: name must be text, not 3",
        ),
        (
            "project.update",
            json!({ "id": project, "pinned": "yes" }),
            "project.update: pinned must be true or false, not \"yes\"",
        ),
        (
            "concept.delete",
            json!({ "id": project }),
            &format!("concept.delete: id must be the id of an existing concept, not \"{project}\""),
        ),
        (
            "project.delete",
            json!({ "id": *missing }),
            &format!("project.delete: id must be the id of an existing project, not \"{missing}\""),
        ),
        (
            "history.undo",
            json!([]),
            "history.undo: pass the parameters as a JSON object",
        ),
    ] {
        let error = nesso.refused(command, params, &person());
        assert_eq!(error.code, ErrorCode::InvalidParameter);
        assert_eq!(error.message, message);
    }
    let error = nesso.refused("concept.rename", json!({}), &person());
    assert_eq!(error.code, ErrorCode::UnknownCommand);
    assert!(error.message.contains("concept.update"), "{error}");
    let error = nesso.refused(
        "project.update",
        json!({ "id": project, "name": null }),
        &person(),
    );
    assert_eq!(error.code, ErrorCode::Core(Core::MissingField));
}

#[test]
fn a_relation_type_is_the_same_on_every_computer() {
    let make = |nesso: &mut Nesso, name: &str| -> Id {
        let [a, b] = ["A", "B"].map(|name| nesso.create("concept.create", json!({ "name": name })));
        let relation = json!({ "source": a, "target": b, "type": name });
        let relation = nesso.create("relation.create", relation);
        let document = nesso.storage.document();
        let relation = document.get(&relation).unwrap();
        relation.reference("type").unwrap().clone()
    };
    let (mut nesso, mut other) = (Nesso::new(), Nesso::new());
    let causes = make(&mut nesso, "Causes");
    // It can never change: documents have it.
    assert_eq!(&*causes, "4b5c03d9-873c-84bf-8f16-f63e9d800fc9");
    assert_eq!(make(&mut other, " causes "), causes);
    assert_ne!(make(&mut other, "caused"), causes);

    // Deleted and made again.
    apply(
        &mut nesso.storage,
        vec![Operation::Delete { id: causes.clone() }],
    )
    .unwrap();
    assert_eq!(make(&mut nesso, "causes"), causes);
    // Taken by one that has another name now.
    let fields = [("name".into(), Some(text("explains")))].into();
    let id = causes.clone();
    apply(&mut nesso.storage, vec![Operation::Update { id, fields }]).unwrap();
    let another = make(&mut nesso, "causes");
    assert_ne!(another, causes);
    assert_eq!(make(&mut nesso, "CAUSES"), another);

    // Also once that one is deleted.
    let id = causes.clone();
    apply(&mut nesso.storage, vec![Operation::Delete { id }]).unwrap();
    let document = nesso.storage.document();
    assert_ne!(relation_type_id("causes", document).unwrap(), causes);

    // Taken by something else, whatever its name, also once it is deleted.
    let mut nesso = Nesso::new();
    let concept = create(
        "concept",
        causes.clone(),
        [("name".into(), text("causes"))].into(),
    );
    apply(&mut nesso.storage, vec![concept]).unwrap();
    assert_ne!(
        relation_type_id("causes", nesso.storage.document()).unwrap(),
        causes
    );
    apply(
        &mut nesso.storage,
        vec![Operation::Delete { id: causes.clone() }],
    )
    .unwrap();
    assert_ne!(make(&mut nesso, "causes"), causes);
}

#[test]
fn relations_reuse_a_type_by_name() {
    let mut nesso = Nesso::new();
    let project = nesso.create("project.create", json!({ "name": "Cells" }));
    let [a, b, c] = ["A", "B", "C"].map(|name| nesso.concept(name, &project));
    let ab = json!({ "source": a, "target": b, "type": " Causes " });
    let ab = nesso.create("relation.create", ab);
    assert_eq!(nesso.type_name(&ab), Some("Causes"));
    let bc = json!({ "source": b, "target": c, "type": "causes" });
    let bc = nesso.create("relation.create", bc);
    assert_eq!(nesso.type_name(&bc), Some("Causes"));
    assert_eq!(nesso.list("relation-type").len(), 1);

    nesso.run("relation.update", json!({ "id": bc, "type": "è" }));
    nesso.run("relation.update", json!({ "id": ab, "type": "È" }));
    assert_eq!(nesso.type_name(&ab), Some("è"));
    nesso.run("relation.update", json!({ "id": ab, "type": " " }));
    assert_eq!(nesso.type_name(&ab), None);
    nesso.run("relation.update", json!({ "id": bc, "type": null }));
    assert_eq!(nesso.type_name(&bc), None);
}

#[test]
fn a_type_written_the_same_wins() {
    let mut nesso = Nesso::new();
    let types = [('1', "CAUSES"), ('2', "Causes"), ('3', "causes")];
    let types = types
        .map(|(digit, name)| create("relation-type", id(digit), fields([("name", text(name))])));
    apply(&mut nesso.storage, types.into()).unwrap();
    let [a, b] = ["A", "B"].map(|name| nesso.create("concept.create", json!({ "name": name })));
    for (typed, found) in [
        ("causes", "causes"),
        ("Causes", "Causes"),
        ("cAuses", "CAUSES"),
    ] {
        let params = json!({ "source": a, "target": b, "type": typed });
        let relation = nesso.create("relation.create", params);
        assert_eq!(nesso.type_name(&relation), Some(found));
    }
}

#[test]
fn concepts_only_in_a_deleted_project_go_on_request() {
    for delete in [true, false] {
        let mut nesso = Nesso::new();
        let project = nesso.create("project.create", json!({ "name": "Cells" }));
        let other = nesso.create("project.create", json!({ "name": "Tissues" }));
        let alone = nesso.concept("Nucleus", &project);
        let shared = nesso.concept("Cell", &project);
        nesso.run(
            "project.add-concept",
            json!({ "project": other, "concept": shared }),
        );
        let nowhere = nesso.create("concept.create", json!({ "name": "Atom" }));

        assert_eq!(
            orphans(nesso.storage.document(), &project),
            [alone.as_str().into()]
        );
        nesso.run(
            "project.delete",
            json!({ "id": project, "delete-orphans": delete }),
        );
        assert_eq!(nesso.has(&alone), !delete);
        assert!(nesso.has(&shared) && nesso.has(&nowhere));
    }
}

#[test]
fn a_removed_concept_goes_only_if_it_is_nowhere_else() {
    let mut nesso = Nesso::new();
    let [first, second] =
        ["Cells", "Tissues"].map(|name| nesso.create("project.create", json!({ "name": name })));
    let concept = nesso.concept("Cell", &first);
    let neighbor = nesso.concept("Nucleus", &first);
    let remove =
        |project: &str| json!({ "project": project, "concept": concept, "delete-orphans": true });

    nesso.run(
        "project.add-concept",
        json!({ "project": second, "concept": concept }),
    );
    nesso.run("project.remove-concept", remove(&first));
    assert!(nesso.has(&concept));
    // It is only in the other project now.
    let error = nesso.refused("project.remove-concept", remove(&first), &person());
    assert_eq!(error.code, ErrorCode::Core(Core::NotFound));
    nesso.run("project.remove-concept", remove(&second));
    assert!(!nesso.has(&concept));

    nesso.run(
        "project.remove-concept",
        json!({ "project": first, "concept": neighbor }),
    );
    assert!(nesso.has(&neighbor));
}

#[test]
fn permissions_cover_everything_a_command_names() {
    let mut nesso = Nesso::new();
    let project = nesso.create("project.create", json!({ "name": "Cells" }));
    let [a, b] = ["A", "B"].map(|name| nesso.concept(name, &project));
    let delete = json!({ "id": project, "delete-orphans": true });
    let remove = json!({ "project": project, "concept": a, "delete-orphans": true });
    let relate = json!({ "source": a, "target": b, "type": "causes" });
    let create = json!({ "name": "C", "project": project });
    for (command, params, write) in [
        ("project.delete", delete, "project"),
        ("project.remove-concept", remove, "membership"),
        ("relation.create", relate, "relation"),
        ("concept.create", create, "concept"),
    ] {
        let error = nesso.refused(
            command,
            params,
            &agent("helper", &["relation-type", "membership"], &[write]),
        );
        assert_eq!(
            error.code,
            ErrorCode::Core(Core::PermissionDenied),
            "{command}"
        );
    }
    let params = json!({ "id": project });
    let helper = agent("helper", &[], &["project"]);
    nesso
        .storage
        .run("project.delete", params, &helper)
        .unwrap();
    assert!(nesso.has(&a) && nesso.has(&b));
}

/// Whether the answer would be yes or no, a caller that can't read gets the same one.
#[test]
fn answers_tell_nothing_the_caller_cannot_read() {
    let mut nesso = Nesso::new();
    let [first, second] =
        ["Cells", "Tissues"].map(|name| nesso.create("project.create", json!({ "name": name })));
    let [a, b] = [&first, &second].map(|project| nesso.concept("Cell", project));
    nesso.run(
        "project.add-concept",
        json!({ "project": second, "concept": a }),
    );
    let relate = |name: &str| json!({ "source": a, "target": b, "type": name });
    nesso.create("relation.create", relate("causes"));
    let unnamed = nesso.create("relation.create", json!({ "source": a, "target": b }));
    let name = |name: &str| json!({ "id": unnamed, "type": name });
    let delete = |project: &str| json!({ "id": project, "delete-orphans": true });

    let blind = agent("helper", &[], &["project", "relation"]);
    for (command, [yes, no]) in [
        ("relation.create", ["causes", "contains"].map(relate)),
        ("relation.update", ["causes", "contains"].map(name)),
        (
            "project.delete",
            [first.as_str(), second.as_str()].map(delete),
        ),
    ] {
        let [yes, no] = [yes, no].map(|params| nesso.refused(command, params, &blind));
        assert_eq!(yes.code, ErrorCode::Core(Core::PermissionDenied));
        assert_eq!(yes.message, no.message, "{command}");
    }
    let clear = json!({ "id": unnamed, "source": b, "target": a, "type": "" });
    nesso.storage.run("relation.update", clear, &blind).unwrap();
}

#[test]
fn what_is_saved_as_it_is_written_is_one_undo_step() {
    let mut nesso = Nesso::new();
    let id = nesso.create("concept.create", json!({ "name": "Cell" }));
    let writer = Caller {
        visit: Some(Visit::default()),
        ..person()
    };
    let write = |nesso: &mut Nesso, note: Json| {
        let params = json!({ "id": id, "note": note });
        nesso.storage.run("concept.update", params, &writer)
    };
    write(&mut nesso, json!("The")).unwrap();
    // One that is refused changes nothing, and the next still joins.
    assert!(write(&mut nesso, json!(1)).is_err());
    write(&mut nesso, json!("The unit")).unwrap();
    nesso.run("history.undo", json!({}));
    assert_eq!(nesso.list("concept")[0].text("note"), None);
    assert_eq!(nesso.last().as_deref(), Some("concept.create"));

    // Written and taken back, it leaves no step, and the disk has to know.
    write(&mut nesso, json!("The")).unwrap();
    write(&mut nesso, Json::Null).unwrap();
    assert_eq!(nesso.last().as_deref(), Some("concept.create"));
    let Nesso {
        storage,
        _folder: folder,
    } = nesso;
    let before = content(storage.document());
    assert!(storage.close().is_ok());
    assert_eq!(content(folder.open().unwrap().document()), before);
}

#[test]
fn only_a_person_undoes_the_changes_of_others() {
    let mut nesso = Nesso::new();
    let [helper, other] = ["helper", "other"].map(editor);
    let create = json!({ "name": "Cell" });
    let step = json!({ "command": "concept.create", "author": { "agent": "helper" } });

    nesso.run("concept.create", create.clone());
    let error = nesso.refused("history.undo", json!({}), &helper);
    assert_eq!(error.code, ErrorCode::NotYourChange);

    nesso
        .storage
        .run("concept.create", create, &helper)
        .unwrap();
    let error = nesso.refused("history.undo", json!({}), &other);
    assert_eq!(error.code, ErrorCode::NotYourChange);
    // It could edit before.
    let reader = Caller {
        permissions: Permissions::Read,
        ..helper.clone()
    };
    let error = nesso.refused("history.undo", json!({}), &reader);
    assert_eq!(error.code, ErrorCode::Core(Core::PermissionDenied));
    assert_eq!(
        nesso
            .storage
            .run("history.undo", json!({}), &helper)
            .unwrap(),
        step
    );
    let error = nesso.refused("history.redo", json!({}), &other);
    assert_eq!(error.code, ErrorCode::NotYourChange);
    assert_eq!(
        nesso
            .storage
            .run("history.redo", json!({}), &helper)
            .unwrap(),
        step
    );
    assert_eq!(nesso.run("history.undo", json!({})), step);
    assert_eq!(nesso.list("concept").len(), 1);
}

/// How many characters a name can have, whatever they are: Rune's fields count the same way.
#[test]
fn a_name_has_a_limit() {
    let mut nesso = Nesso::new();
    let [a, b] = ["A", "B"].map(|name| nesso.create("concept.create", json!({ "name": name })));
    let relate = |name| json!({ "source": a, "target": b, "type": name });
    for (type_name, param, limit) in [
        ("concept", "name", 60),
        ("project", "name", 70),
        ("relation", "type", 30),
    ] {
        // The last is two characters, a letter and its accent.
        for letter in ["a", "è", "🌱", "e\u{301}"] {
            let long = letter.repeat(limit);
            let [most, over] = [limit, limit + 1].map(|n| long.chars().take(n).collect::<String>());
            let over = if over == most {
                format!("{over}a")
            } else {
                over
            };
            let params = |name: &str| match type_name {
                "relation" => relate(name.to_owned()),
                _ => json!({ "name": name }),
            };
            let [create, update] = ["create", "update"].map(|verb| format!("{type_name}.{verb}"));
            let id = nesso.create(&create, params(&most));
            nesso.run(&update, json!({ "id": id, param: "short" }));
            nesso.run(&update, json!({ "id": id, param: most }));
            for (command, params) in [
                (create, params(&over)),
                (update, json!({ "id": id, param: over })),
            ] {
                let error = nesso.refused(&command, params, &person());
                let length = limit + 1;
                let code = ErrorCode::NameTooLong {
                    limit: limit as u32,
                    length: length as u32,
                };
                assert_eq!(error.code, code);
                let says = format!("at most {limit} characters, and this has {length}");
                assert!(error.message.contains(&says), "{}", error.message);
            }
            nesso.run(&format!("{type_name}.delete"), json!({ "id": id }));
        }
    }
    nesso.create("group.create", json!({ "name": "a".repeat(200) }));
}

#[test]
fn a_longer_name_stays_until_it_changes() {
    let mut nesso = Nesso::new();
    let long = "a".repeat(80);
    let [first, second, third] = ['1', '2', '3'].map(id);
    let kept = ["concept", "project", "relation-type"]
        .into_iter()
        .zip([&first, &second, &third]);
    let kept =
        kept.map(|(type_name, id)| create(type_name, id.clone(), fields([("name", text(&long))])));
    apply(&mut nesso.storage, kept.collect()).unwrap();
    for (id, type_name) in [(&first, "concept"), (&second, "project")] {
        let update = format!("{type_name}.update");
        nesso.run(&update, json!({ "id": **id, "note": "A note" }));
        nesso.run(&update, json!({ "id": **id, "name": long }));
        nesso.create(&format!("{type_name}.create"), json!({ "name": long }));
        let shorter = json!({ "id": **id, "name": long[1..] });
        nesso.refused(&update, shorter, &person());
    }
    let other = nesso.create("concept.create", json!({ "name": "Cell" }));
    let relation = json!({ "source": *first, "target": other, "type": long });
    // It would learn that the name is there.
    let blind = agent("helper", &[], &["relation"]);
    let error = nesso.refused("relation.create", relation.clone(), &blind);
    assert_eq!(error.code.as_str(), "name-too-long");
    let relation = nesso.create("relation.create", relation);
    assert_eq!(nesso.type_name(&relation), Some(&*long));
    nesso.run(
        "relation.update",
        json!({ "id": relation, "source": other, "target": *first }),
    );
}
