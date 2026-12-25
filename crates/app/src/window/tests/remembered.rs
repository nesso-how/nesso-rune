use super::*;
use crate::filter::Filter;
use crate::remembered::{on_placement, place, read, write, write_whole};

fn open(folder: &Folder) -> Window {
    let mut window = Window::new();
    window.ui.state.open(Ok(folder.0.clone()), &read(&folder.0));
    window.wait_open();
    window
}

/// The width of the Explorer and of the details, and whether each is shown.
fn panels(window: &Window) -> [(f32, bool); 2] {
    let nesso = &window.ui.state;
    [nesso.sidebar, nesso.details.pane].map(|pane| (pane.width(), pane.is_open()))
}

#[test]
fn the_window_reopens_as_it_was() {
    let folder = Folder::new("remembered");
    let mut window = open(&folder);
    window.click("New project");
    window.write("Biology");
    window.shortcut('=');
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
        nesso.details.pane.set_open(false);
        on_placement(nesso, normal, tx);
        on_placement(nesso, full, tx);
    });
    window.frame();
    let project = window.ui.state.explorer.open.clone();
    assert!(project.is_some());
    window.click_on("tree-item", "Projects");
    let filter =
        json!([{ "project": project, "hidden": true }, { "group": null, "hidden": false }]);
    let marks = Filter::from_json(&filter);
    window.update(|nesso| {
        nesso.graph.filter = marks;
        nesso.graph.closed.insert(None);
    });
    window.quit();

    assert_eq!(place(&read(&folder.0)), Some(normal));
    let mut window = open(&folder);
    assert_eq!(panels(&window), [(300.0, true), (400.0, false)]);
    assert_eq!(window.ui.state.zoom.steps(), 1);
    assert_eq!(window.ui.state.explorer.open, project);
    assert!(window.ui.state.explorer.closed().eq(["ungrouped"]));
    assert_eq!(window.ui.state.place, Some(normal));
    assert_eq!(window.ui.state.graph.filter.to_json(), filter);
    assert!(window.ui.state.graph.closed.contains(&None));

    // As after a restore, when the project may not be there.
    window.run("project.delete", json!({ "id": project }));
    window.quit();
    let mut remembered = read(&folder.0);
    assert_eq!(remembered["project"], Json::Null);
    remembered["project"] = json!(project);
    write(&folder.0, &remembered).unwrap();
    let nesso = open(&folder).ui.state;
    assert_eq!(nesso.explorer.open, None);
    assert_eq!(nesso.graph.filter.to_json(), json!([filter[1]]));
}

#[test]
fn a_new_version_tells_its_news_once() {
    let folder = Folder::new("news");
    let mut window = open(&folder);
    assert!(
        !window.ui.state.news.is_new,
        "nothing is new the first time"
    );
    window.quit();
    let mut remembered = read(&folder.0);
    remembered["version"] = json!("0.0.1");
    write(&folder.0, &remembered).unwrap();

    let mut window = open(&folder);
    window.click("What's new");
    assert!(window.ui.state.news.is_open);
    window.click("Close");
    assert!(!window.ui.state.has_dialog());
    window.quit();
    assert!(!open(&folder).ui.state.news.is_new);
}

#[test]
fn what_cannot_be_read_keeps_its_default() {
    let folder = Folder::new("unreadable-window");
    fs::create_dir_all(&folder.0).unwrap();
    let defaults = panels(&Window::new());
    let cases = [
        ("", defaults),
        (r#"{ "explorer": 300, "det"#, defaults),
        ("[]", defaults),
        (
            r#"{ "project": 1, "explorer": 300, "details": "wide",
              "explorer-open": false, "details-open": 0, "filter": 1, "closed-groups": [1],
              "explorer-closed": [1, "gone"],
              "window": { "position": [1e99, 0],
              "size": [-1, 5], "scale": 1 } }"#,
            [(300.0, false), defaults[1]],
        ),
    ];
    for (text, expected) in cases {
        fs::write(folder.0.join("window.json"), text).unwrap();
        let mut window = open(&folder);
        assert_eq!(panels(&window), expected, "{text}");
        assert!(window.ui.state.place.is_none(), "{text}");
        window.quit();
    }
}

#[test]
fn writing_a_file_touches_no_other() {
    let folder = Folder::new("whole");
    fs::create_dir_all(&folder.0).unwrap();
    let at = |name: &str| folder.0.join(name);
    for name in ["Memory.json.part", "nesso-0.part"] {
        fs::write(at(name), "mine").unwrap();
    }
    for text in ["first", "second"] {
        write_whole(&at("Memory.json"), text).unwrap();
        assert_eq!(fs::read_to_string(at("Memory.json")).unwrap(), text);
    }
    for name in ["Memory.json.part", "nesso-0.part"] {
        assert_eq!(fs::read_to_string(at(name)).unwrap(), "mine");
    }
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 3);
}

#[cfg(unix)]
#[test]
fn writing_to_a_link_writes_what_it_points_to() {
    use std::os::unix::fs::symlink;
    let folder = Folder::new("link");
    fs::create_dir_all(folder.0.join("else")).unwrap();
    let (link, real) = (folder.0.join("link.json"), folder.0.join("else/real.json"));
    symlink("else/real.json", &link).unwrap();
    // It points to nothing: better an error than losing the link.
    assert!(write_whole(&link, "lost").is_err());
    assert!(link.is_symlink());
    fs::write(&real, "before").unwrap();
    write_whole(&link, "after").unwrap();
    assert!(link.is_symlink());
    assert_eq!(fs::read_to_string(&real).unwrap(), "after");
    assert_eq!(fs::read_dir(folder.0.join("else")).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn writing_a_file_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("private");
    fs::create_dir_all(&folder.0).unwrap();
    let file = folder.0.join("private.json");
    fs::write(&file, "before").unwrap();
    // Neither is what a new file gets.
    for mode in [0o600, 0o640] {
        fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        write_whole(&file, "after").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "after");
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            mode
        );
    }
}
