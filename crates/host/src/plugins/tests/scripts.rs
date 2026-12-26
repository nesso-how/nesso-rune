use super::*;
use crate::commands::relation_type_id;
use nesso_core::Permissions;

impl Nesso {
    fn script(&mut self, code: &str, caller: &Caller) -> Result<Json, Error> {
        self.plugins.run_script(code, caller, &mut self.storage)
    }
}

#[test]
fn a_script_answers_like_a_console() {
    let mut nesso = Nesso::new();
    for (code, answer) in [
        ("nesso.list('concept').length", json!(1)),
        (
            "const all: any[] = nesso.list('concept'); return all[0].fields.name; 2",
            json!("Memory"),
        ),
        (
            "const nesso = require('nesso'); nesso.get('none')",
            Json::Null,
        ),
        ("const nothing = 1", Json::Null),
    ] {
        assert_eq!(nesso.script(code, &person()), Ok(answer), "{code}");
    }
}

#[test]
fn a_script_is_one_step_of_whoever_runs_it() {
    let mut nesso = Nesso::new();
    let before = nesso.records();
    let code = "for (const name of ['Sleep', 'Dream']) nesso.run('concept.create', { name });
        const [{ id }] = nesso.list('concept', { name: 'Dream' });
        nesso.apply([{ update: id, fields: { note: 'Seen at night' } }])";
    nesso.script(code, &editor("helper")).unwrap();
    assert_eq!(nesso.records().len(), before.len() + 2);
    let step = nesso.storage.document().next_undo().unwrap();
    let author = Author::Agent("helper".into());
    assert_eq!((&step.author, &*step.command), (&author, "run"));

    nesso.run("history.undo", json!({})).unwrap();
    assert_eq!(nesso.records(), before);
}

#[test]
fn a_relation_type_made_by_a_script_is_that_of_the_commands() {
    let mut nesso = Nesso::new();
    let code = "nesso.apply([{ create: 'relation-type', fields: { name: 'Follows' } }]);
        return nesso.list('relation-type', { name: 'Follows' })[0].id";
    let id = nesso.script(code, &person()).unwrap();
    let expected = relation_type_id("follows", nesso.storage.document()).unwrap();
    assert_eq!(id, json!(*expected));
}

#[test]
fn a_script_that_fails_changes_nothing() {
    let create = "nesso.run('concept.create', { name: 'Lost' });";
    for (code, problem, message) in [
        ("null.x", ErrorCode::ScriptFailed, "run:1:"),
        ("while (true) {}", ErrorCode::ScriptFailed, "too long"),
        (
            "require('@rune/ui').row({})",
            ErrorCode::ScriptFailed,
            "can't use the elements of Rune",
        ),
        (
            "try { nesso.apply([{ create: 'concept', id: crypto.randomUUID(), fields: {} }]) } catch {}",
            ErrorCode::Core(Core::MissingField),
            "name",
        ),
        (
            "nesso.run('history.undo')",
            ErrorCode::UnknownCommand,
            "on its own",
        ),
    ] {
        let mut nesso = Nesso::new();
        let before = nesso.records();
        let error = nesso.script(&format!("{create} {code}"), &editor("helper"));
        let error = error.unwrap_err();
        assert_eq!(error.code, problem, "{error}");
        assert!(error.message.contains(message), "{error}");
        assert_eq!(nesso.records(), before);
    }
    let error = Nesso::new().script("let a = 1\nlet = 2 +", &person());
    let error = error.unwrap_err();
    assert_eq!(error.code, ErrorCode::ScriptFailed);
    assert!(error.message.contains("run:2:"), "{error}");
}

#[test]
fn who_can_only_read_changes_nothing() {
    let reader = Caller {
        permissions: Permissions::Read,
        ..editor("helper")
    };
    let mut nesso = Nesso::with("nesso.run('project.create', { name: 'Lost' })");
    let before = nesso.records();
    let read = "nesso.list('tally.count').length + nesso.list('concept').length";
    assert_eq!(nesso.script(read, &reader), Ok(json!(1)));

    let denied = ErrorCode::Core(Core::PermissionDenied);
    for code in [
        "nesso.run('concept.create', { name: 'Lost' })",
        "nesso.apply([{ create: 'project', id: crypto.randomUUID(), fields: { name: 'Lost' } }])",
    ] {
        assert_eq!(nesso.script(code, &reader).unwrap_err().code, denied);
    }
    for command in ["tally.test", "concept.create"] {
        let params = match command {
            "tally.test" => json!({}),
            _ => json!({ "name": "Lost" }),
        };
        let result = nesso
            .plugins
            .run(command, params, &reader, &mut nesso.storage);
        assert_eq!(result.unwrap_err().code, denied);
    }
    assert_eq!(nesso.records(), before);
}
