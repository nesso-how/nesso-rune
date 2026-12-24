use super::*;
use crate::storage::tests::Folder;
use std::fs;

fn refused(folder: &Folder, name: &str) -> Error {
    access(&folder.0, name).expect_err("it must not pass")
}

fn folder(settings: &str) -> Folder {
    let folder = Folder::new();
    fs::write(folder.0.join("settings.json"), settings).unwrap();
    folder
}

#[test]
fn an_agent_has_the_permission_the_person_gave() {
    let folder = folder(
        r#"{ "theme": "mist", "agents": { "claude": "edit", "gpt-5": "read", "Terminal": "read" } }"#,
    );
    for (name, given) in [
        ("claude", Some(Access::Edit)),
        ("gpt-5", Some(Access::Read)),
        (NAMELESS, Some(Access::Read)),
        ("gpt", None),
    ] {
        assert_eq!(access(&folder.0, name), Ok(given), "{name}");
    }
}

#[test]
fn a_permission_is_given_without_touching_the_rest() {
    let folder = Folder::new();
    allow(&folder.0, "claude", Access::Read).unwrap();
    assert_eq!(access(&folder.0, "claude"), Ok(Some(Access::Read)));

    let file = folder.0.join("settings.json");
    let settings = r#"{ "theme": "mist", "agents": { "gpt": "read", "claude": "read" } }"#;
    fs::write(&file, settings).unwrap();
    allow(&folder.0, "claude", Access::Edit).unwrap();
    let after: Json = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let agents = json!({ "gpt": "read", "claude": "edit" });
    assert_eq!(after, json!({ "theme": "mist", "agents": agents }));

    // The person can still correct them.
    fs::write(&file, "{ theme").unwrap();
    allow(&folder.0, "claude", Access::Edit).unwrap_err();
    assert_eq!(fs::read_to_string(&file).unwrap(), "{ theme");
}

#[test]
fn unreadable_settings_give_nothing() {
    for settings in [
        "",
        "[]",
        r#"{ "agents": ["claude"] }"#,
        r#"{ "agents": { "claude": "write" } }"#,
        r#"{ "agents": { "claude": true } }"#,
    ] {
        let error = refused(&folder(settings), "claude");
        assert_eq!(error.code, ErrorCode::InvalidSettings, "{settings}");
        // It could otherwise give itself the permission.
        assert!(error.message.contains("ask the person"), "{error}");
        assert!(!error.message.contains("settings.json"), "{error}");
    }
}

#[test]
fn a_name_cannot_pass_for_another() {
    let long = "a".repeat(LONGEST + 1);
    for name in [
        "", "Claude", "terminal", "TERMINAL", "you", "person", "nesso", "my agent", "claude\n",
        "clаude", "-as", "5", &long,
    ] {
        let settings = format!(r#"{{ "agents": {{ {name:?}: "edit" }} }}"#);
        let error = refused(&folder(&settings), name);
        assert_eq!(error.code, ErrorCode::InvalidParameter, "{name:?}");
    }
}
