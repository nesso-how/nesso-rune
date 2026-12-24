use super::*;
use crate::storage::tests::Folder;

fn refused(folder: &Folder, name: &str) -> Error {
    caller(&folder.0, name).err().expect("it must not pass")
}

fn folder(settings: &str) -> Folder {
    let folder = Folder::new();
    fs::write(folder.0.join("settings.json"), settings).unwrap();
    folder
}

#[test]
fn an_agent_has_the_permission_the_person_gave() {
    let folder = folder(
        r#"{ "theme": "dark", "agents": { "claude": "edit", "gpt-5": "read", "Terminal": "read" } }"#,
    );
    for (name, permissions) in [
        ("claude", Permissions::All),
        ("gpt-5", Permissions::Read),
        (NAMELESS, Permissions::Read),
    ] {
        let caller = caller(&folder.0, name).unwrap();
        assert_eq!(caller.author, Author::Agent(name.into()));
        assert_eq!(caller.permissions, permissions);
    }
}

#[test]
fn no_permission_unless_it_is_there() {
    let denied = ErrorCode::Core(Core::PermissionDenied);
    for (settings, code) in [
        ("{}", denied),
        (r#"{ "agents": { "gpt": "edit" } }"#, denied),
        ("", ErrorCode::InvalidSettings),
        ("[]", ErrorCode::InvalidSettings),
        (r#"{ "agents": ["claude"] }"#, ErrorCode::InvalidSettings),
        (
            r#"{ "agents": { "claude": "write" } }"#,
            ErrorCode::InvalidSettings,
        ),
        (
            r#"{ "agents": { "claude": true } }"#,
            ErrorCode::InvalidSettings,
        ),
    ] {
        let error = refused(&folder(settings), "claude");
        assert_eq!(error.code, code, "{settings}");
        // It could otherwise give itself the permission.
        assert!(error.message.contains("ask the person"), "{error}");
        assert!(!error.message.contains("settings.json"), "{error}");
    }
    let error = refused(&Folder::new(), "claude");
    assert_eq!(error.code, denied);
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
