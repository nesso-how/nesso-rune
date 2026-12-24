//! The color picker over the map, on the concepts "sand" and "sky", which have those colors.

use super::*;
use nesso_ui::chosen_color;
use rune::{Color, PaintCommand};

const BOTH: [&str; 2] = ["sand", "sky"];

/// With the picker open on both.
fn picker() -> Window {
    let mut window = Window::scene("style-several");
    window.open_picker("Mixed");
    window
}

impl Window {
    /// `color` is the name on the swatch.
    pub fn open_picker(&mut self, color: &str) {
        self.scroll_down();
        self.click(color);
        assert!(self.ui.state.picker.is_open());
    }

    pub fn square(&self) -> (f32, f32) {
        self.find("Saturation and brightness", &["slider"])
    }

    /// The colors that these concepts have in the document.
    fn colors<const N: usize>(&self, names: [&str; N]) -> [Option<&str>; N] {
        names.map(|name| {
            let nodes = self.document().list("maps.node", &Fields::new()).unwrap();
            let name_of = |node: &Record| {
                let membership = self.document().get(node.reference("membership")?)?;
                let concept = self.document().get(membership.reference("concept")?)?;
                Some(concept.text("name")? == name)
            };
            let node = nodes.iter().find(|node| name_of(node) == Some(true));
            let node = self.document().get(&node?.id)?;
            node.text("color")
        })
    }

    /// The colors that the map draws under these names.
    fn drawn<const N: usize>(&mut self, names: [&str; N]) -> [Color; N] {
        let drawn = self.ui.frame_snapshot(0.0).snapshot.commands;
        names.map(|name| {
            let is_name =
                |it: &PaintCommand| matches!(it, PaintCommand::Text(it) if *it.display == *name);
            let name = drawn.iter().position(is_name).unwrap();
            let PaintCommand::Text(text) = &drawn[name] else {
                unreachable!()
            };
            let [x, y] = text.baseline_origin;
            let under = drawn[..name].iter().rev().find_map(|it| match it {
                PaintCommand::Fill { shape, color, .. } => {
                    let [left, top, width, height] = shape.rect;
                    let is_under =
                        (left..left + width).contains(&x) && (top..top + height).contains(&y);
                    is_under.then_some(*color)
                }
                _ => None,
            });
            under.unwrap()
        })
    }

    fn last_step(&self) -> String {
        self.document().next_undo().unwrap().command.to_string()
    }

    fn code(&mut self, code: &str) {
        self.click_on("text-input", "Code");
        self.write(code);
    }

    /// Nothing was saved, and with these concepts selected the swatch shows no other color.
    fn is_as_before(&mut self) {
        assert!(!self.ui.state.picker.is_open());
        assert_eq!(self.colors(["sand"]), [Some("sand")]);
        let concepts = self.ui.state.details.concepts.iter();
        let sand = concepts.filter(|it| it.text("name") == Some("sand"));
        let sand: Vec<_> = sand.map(|it| it.id.to_string()).collect();
        self.update(|nesso| {
            nesso.details.closed.clear();
            details::select(nesso, sand);
        });
        assert!(self.shows("Sand", BUTTONS));
    }
}

#[test]
fn a_drag_in_the_picker_is_one_step_for_every_selected_concept() {
    let mut window = picker();
    let import = window.last_step();
    let before = window.drawn(BOTH);
    assert_eq!(
        before,
        BOTH.map(|color| chosen_color(color, false).unwrap())
    );
    let end = window.hold_at(window.square(), (30.0, 20.0));
    let [sand, sky] = window.drawn(BOTH);
    assert!(sand == sky && !before.contains(&sand));
    assert_eq!(window.colors(BOTH), BOTH.map(Some));
    window.press(Key::Escape);
    assert_eq!(window.drawn(BOTH), before);
    window.release(end);
    assert_eq!(window.colors(BOTH), BOTH.map(Some));
    assert_eq!(window.last_step(), import);

    let (x, y) = window.hold_at(window.square(), (30.0, 20.0));
    window.ui.pointer_move(x + 10.0, y);
    window.release((x + 20.0, y));
    let [sand, sky] = window.colors(BOTH);
    assert!(sand.unwrap().starts_with('#'));
    assert_eq!(sand, sky);
    window.press(Key::Escape);
    assert!(!window.ui.state.picker.is_open());
    window.shortcut('z');
    assert_eq!(window.colors(BOTH), BOTH.map(Some));
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn a_preset_or_no_color_goes_to_every_selected_concept() {
    let mut window = picker();
    window.click_on("radio-button", "Mint");
    assert_eq!(window.colors(BOTH), [Some("mint"); 2]);
    window.click_on("radio-button", "No color");
    assert_eq!(window.colors(BOTH), [None; 2]);
    window.press(Key::Escape);
    assert!(window.shows("No color", BUTTONS));
    window.shortcut('z');
    assert!(window.shows("Mint", BUTTONS));
    window.shortcut('z');
    assert!(window.shows("Mixed", BUTTONS));
}

#[test]
fn a_code_is_saved_on_closing_only_if_it_is_whole() {
    let close: [fn(&mut Window); 2] = [
        |window| window.press(Key::Escape),
        // Outside the picker.
        |window| window.click_at((320.0, 600.0)),
    ];
    for close in close {
        for (code, saved) in [
            ("#12ab3", None),
            ("#12ab340", None),
            ("12AB34", Some("#12ab34")),
        ] {
            let mut window = picker();
            window.code(code);
            assert_eq!(window.colors(BOTH), BOTH.map(Some));
            close(&mut window);
            assert!(!window.ui.state.picker.is_open());
            let expected = saved.map_or(BOTH.map(Some), |code| [Some(code); 2]);
            assert_eq!(window.colors(BOTH), expected, "{code}");
            assert!(window.shows(saved.unwrap_or("Mixed"), BUTTONS));
            assert_eq!(window.ui.state.details.selected.len(), 2);
        }
    }

    let mut window = picker();
    window.code("#12ab34");
    let folder = Folder(window.ui.state.scene.take().unwrap());
    window.quit();
    let (path, mut window) = (folder.0.clone(), Window::new());
    window.update(|nesso| nesso.open(Ok(path), &json!({})));
    window.wait_open();
    assert_eq!(window.colors(BOTH), [Some("#12ab34"); 2]);
}

#[test]
fn a_picker_that_is_no_longer_about_the_same_gives_up_its_color() {
    let changes: [fn(&mut Nesso); 5] = [
        |nesso| {
            let other = nesso.details.concepts.iter();
            let mut other = other.filter(|it| it.text("name") == Some("mint"));
            let other = other.next().unwrap().id.to_string();
            details::select(nesso, Some(other));
        },
        |nesso| {
            let concepts = nesso.details.concepts.iter();
            let mut sky = concepts.filter(|it| it.text("name") == Some("sky"));
            let sky = sky.next().unwrap().id.to_string();
            nesso.run("concept.delete", json!({ "id": sky })).unwrap();
        },
        |nesso| {
            let project = nesso.explorer.open.clone();
            nesso
                .run("project.create", json!({ "name": "Other" }))
                .unwrap();
            nesso
                .run("project.delete", json!({ "id": project }))
                .unwrap();
            nesso.run("history.undo", json!({})).unwrap();
            nesso.show();
        },
        |nesso| details::go(nesso, None, None),
        |nesso| {
            nesso.details.closed.insert("maps.sections.style".into());
        },
    ];
    for change in changes {
        for draws_first in [true, false] {
            let mut window = picker();
            let project = window.ui.state.explorer.open.clone();
            let end = window.hold_at(window.square(), (30.0, 20.0));
            change(&mut window.ui.state);
            if draws_first {
                window.update(|_| {});
                assert!(!window.ui.state.picker.is_open());
            }
            window.release(end);
            window.update(|nesso| details::go(nesso, project, None));
            window.is_as_before();
        }
    }
}

#[test]
fn a_change_of_something_else_leaves_the_picker_open() {
    let mut window = picker();
    let end = window.hold_at(window.square(), (30.0, 20.0));
    window.run("concept.create", json!({ "name": "Another" }));
    window.release(end);
    assert!(window.ui.state.picker.is_open());
    assert!(window.colors(["sand"])[0].unwrap().starts_with('#'));
}

#[test]
fn a_plugin_that_fails_closes_its_picker() {
    let fails = [
        // In the event, and in drawing what it changes.
        (
            "onChange({ phase, color }) {",
            "if (phase === 'end') throw new Error('no');",
        ),
        (
            "onChange({ phase, color }) {",
            "if (phase === 'move') throw new Error('no');",
        ),
        (
            "style(view, { project, selection }) {",
            "if (tried) throw new Error('no');",
        ),
    ];
    for (at, fail) in fails {
        let mut window = Window::new();
        window.update(move |nesso| {
            let (_, scene) = SCENES
                .iter()
                .find(|(it, _)| *it == "style-several")
                .unwrap();
            scene(nesso);
            let maps = include_str!("../../../../../plugins/maps/init.js");
            let maps = maps.replace(at, &format!("{at} {fail}"));
            map::enable(nesso, plugins::bundled().with("init.js", maps));
        });
        window.open_picker("Mixed");
        let end = window.hold_at(window.square(), (30.0, 20.0));
        window.release(end);
        if window.shows("Try again", BUTTONS) {
            window.click("Try again");
        } else {
            assert!(window.ui.state.refused.is_some(), "{fail}");
        }
        window.is_as_before();
    }
}

#[test]
fn an_open_picker_keeps_the_keys_from_the_map() {
    let mut window = Window::scene("style-several");
    let before = (window.names("concept"), window.place("sand"));
    window.open_picker("Mixed");
    let import = window.last_step();
    // On the presets, the square, the hue, and the code.
    for _ in 0..4 {
        for key in [Key::Delete, Key::Backspace, Key::Text("f".into())] {
            window.press(key);
        }
        for letter in ['z', 'k', 'a', 'l'] {
            window.shortcut(letter);
        }
        window.press(Key::Tab);
    }
    assert!(window.ui.state.picker.is_open());
    assert!(!window.ui.state.search.list.is_open());
    assert_eq!(window.last_step(), import);
    // Tab went around, back to the presets, where an arrow only moves. On the square it chooses.
    window.press(Key::Right);
    assert_eq!(window.colors(BOTH), BOTH.map(Some));
    window.press(Key::Tab);
    window.press(Key::Right);
    let [first, _] = window.colors(BOTH).map(|color| color.map(str::to_owned));
    assert!(first.as_ref().unwrap().starts_with('#'));
    window.press(Key::Right);
    window.press(Key::Escape);
    assert_eq!((window.names("concept"), window.place("sand")), before);
    window.shortcut('z');
    assert_eq!(window.colors(["sand"]), [first.as_deref()]);
}
