use super::*;
use crate::remembered::{on_placement, place, read, write};

fn open(folder: &Folder) -> Window {
    let mut window = Window::new();
    window.ui.state.open(Ok(folder.0.clone()), &read(&folder.0));
    window.wait(|nesso| matches!(nesso.phase, Phase::Open(_)));
    window.frame();
    window
}

fn widths(window: &Window) -> (f32, f32) {
    let nesso = &window.ui.state;
    (nesso.sidebar.width(), nesso.details.pane.width())
}

/// At once, as on a logout.
fn quit(window: &mut Window) {
    assert!(window.ui.request_quit(QuitReason::SessionEnd) == QuitResponse::Quit);
}

#[test]
fn the_window_reopens_as_it_was() {
    let folder = Folder::new("remembered");
    let mut window = open(&folder);
    window.click("New project");
    window.write("Biology");
    let normal = WindowPlacement {
        position: (-500, 40),
        content_size: (1600, 1200),
        scale: 2.0,
        ..Default::default()
    };
    let full = WindowPlacement {
        content_size: (3000, 2000),
        full_screen: true,
        ..normal
    };
    let handle = window.ui.state.handle.clone();
    handle.update(move |nesso, tx| {
        nesso.sidebar.set_width(300.0);
        nesso.details.pane.set_width(400.0);
        on_placement(nesso, normal, tx);
        on_placement(nesso, full, tx);
    });
    window.frame();
    let project = window.ui.state.explorer.open.clone();
    assert!(project.is_some());
    quit(&mut window);

    assert_eq!(place(&read(&folder.0)), Some(normal));
    let mut window = open(&folder);
    assert_eq!(widths(&window), (300.0, 400.0));
    assert_eq!(window.ui.state.explorer.open, project);
    assert_eq!(window.ui.state.place, Some(normal));

    // As after a restore, when the project may not be there.
    let id = project.clone();
    window.update(move |nesso| {
        nesso.run("project.delete", json!({ "id": id }));
    });
    quit(&mut window);
    let mut remembered = read(&folder.0);
    assert_eq!(remembered["project"], Json::Null);
    remembered["project"] = json!(project);
    write(&folder.0, &remembered).unwrap();
    assert_eq!(open(&folder).ui.state.explorer.open, None);
}

#[test]
fn what_cannot_be_read_keeps_its_default() {
    let folder = Folder::new("unreadable-window");
    fs::create_dir_all(&folder.0).unwrap();
    let defaults = widths(&Window::new());
    let cases = [
        ("", defaults),
        (r#"{ "explorer": 300, "det"#, defaults),
        ("[]", defaults),
        (
            r#"{ "project": 1, "explorer": 300, "details": "wide", "window": { "position": [1e99, 0],
              "size": [-1, 5], "scale": 1 } }"#,
            (300.0, defaults.1),
        ),
    ];
    for (text, expected) in cases {
        fs::write(folder.0.join("window.json"), text).unwrap();
        let mut window = open(&folder);
        assert_eq!(widths(&window), expected, "{text}");
        assert!(window.ui.state.place.is_none(), "{text}");
        quit(&mut window);
    }
}
