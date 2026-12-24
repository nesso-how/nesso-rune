//! Copying or cutting concepts, and pasting them.

use super::components::with_view;
use super::map::ELSEWHERE;
use super::*;
use crate::clipboard;
use nesso_core::Value;
use rune::ClipboardContent;
use std::{collections::BTreeMap, sync::Arc};

/// Another project of the scene "map-concepts", with two of its concepts.
const OTHER: &str = "Better sleep and memory";

impl Window {
    /// What a copy writes on the system's clipboard.
    fn copied(&mut self) -> Option<String> {
        let copy = self.ui.take_copy_request();
        copy.map(|copy| copy.content().text().to_owned())
    }

    fn copy(&mut self) -> String {
        self.shortcut('c');
        self.copied().expect("something is copied")
    }

    /// Presses Cmd+V, and returns the request to read the clipboard, if there is one.
    pub fn ask_to_paste(&mut self) -> Option<u64> {
        self.shortcut('v');
        self.ui.take_clipboard_read_requests().pop().map(|it| it.id)
    }

    fn answer(&mut self, request: u64, text: &str) {
        let content = ClipboardContent::new(text);
        assert!(self.ui.complete_clipboard_read(request, content));
        self.frame();
    }

    pub fn paste(&mut self, text: &str) {
        let request = self.ask_to_paste().expect("the clipboard is read");
        self.answer(request, text);
    }

    /// How many concepts the open project has.
    pub fn here(&self) -> usize {
        self.ui.state.details.concepts.len()
    }

    /// The ids of those of the open project.
    fn concepts(&self) -> Vec<String> {
        let concepts = self.ui.state.details.concepts.iter();
        concepts.map(|it| it.id.to_string()).collect()
    }

    pub fn open_new_project(&mut self) {
        self.update(|nesso| {
            let project = nesso.run("project.create", json!({ "name": "New" }));
            let id = project.unwrap()["id"].as_str().unwrap().to_owned();
            details::go(nesso, Some(id), None);
        });
    }
}

#[test]
fn pasted_concepts_are_the_same_ones_in_one_step() {
    let mut window = Window::scene("map-concepts");
    let concepts = window.names("concept");
    let text = window.copy();
    assert_eq!(text, "Attention\nExercise\nMemory\nSleep");
    window.click(OTHER);
    assert_eq!(window.here(), 2);
    // Some systems change the ends of lines.
    window.paste(&(text.replace('\n', "\r\n") + "\r\n"));
    assert_eq!(window.here(), 4);
    assert_eq!(window.counted(), "4 concepts");
    assert_eq!(window.names("concept"), concepts);
    undo(&mut window);
    assert_eq!(window.here(), 2);
    window.run("history.redo", json!({}));

    // Again, they are only selected, and there is nothing more to undo.
    window.press(Key::Escape);
    window.paste(&text);
    assert_eq!(window.counted(), "4 concepts");
    undo(&mut window);
    assert_eq!(window.here(), 2);
}

#[test]
fn copying_a_relation_takes_the_concepts_at_its_ends() {
    let mut window = Window::scene("map");
    assert_eq!(window.counted(), "1 relation");
    window.click("More");
    window.click_in_menu("Copy");
    let text = window.copied().expect("something is copied");
    assert_eq!(text, "Memory\nSleep");
    // Copying nothing keeps it.
    window.press(Key::Escape);
    window.shortcut('c');
    assert_eq!(window.copied(), None);
    window.open_new_project();
    window.paste(&text);
    assert_eq!(window.counted(), "2 concepts");
    assert!(window.shows("strengthens", &["label"]));
}

#[test]
fn concepts_are_copied_from_the_graph_but_not_pasted_there() {
    let mut window = Window::scene("graph-concepts");
    let text = window.copy();
    assert_eq!(window.ask_to_paste(), None);
    window.open_new_project();
    window.paste(&text);
    assert_eq!(window.here(), text.lines().count());
}

#[test]
fn concepts_deleted_in_the_meantime_are_skipped() {
    let mut window = Window::scene("map-concepts");
    let text = window.copy();
    window.open_new_project();
    let delete = |window: &mut Window, name| {
        let id = window.concept(name);
        window.run("concept.delete", json!({ "id": id }));
    };
    delete(&mut window, "Sleep");
    let request = window.ask_to_paste().unwrap();
    delete(&mut window, "Memory");
    window.answer(request, &text);
    assert_eq!(window.counted(), "2 concepts");
    assert_eq!(window.ui.state.refused, None);

    delete(&mut window, "Attention");
    delete(&mut window, "Exercise");
    window.paste(&text);
    assert_eq!(window.here(), 0);
    assert_eq!(window.ui.state.refused, None);
}

#[test]
fn nothing_is_pasted_if_the_clipboard_has_something_else() {
    let mut window = Window::scene("map-concepts");
    window.copy();
    window.open_new_project();
    window.paste("Attention");
    assert_eq!(window.here(), 0);
    assert_eq!(window.ui.state.refused, None);
    window.paste("");
    assert_eq!(window.here(), 0);
    assert!(window.ui.state.refused.is_some());
}

#[test]
fn a_late_answer_pastes_nothing_elsewhere() {
    let mut window = Window::scene("map-concepts");
    let text = window.copy();
    window.open_new_project();
    let request = window.ask_to_paste().unwrap();
    window.click(OTHER);
    window.answer(request, &text);
    assert_eq!(window.here(), 2);
    // Nor behind a question.
    let request = window.ask_to_paste().unwrap();
    window.update(|nesso| nesso.question = Some(messages::Question::Unsaved(String::new())));
    window.answer(request, &text);
    assert_eq!(window.here(), 2);
}

#[test]
fn fields_dialogs_and_menus_keep_their_own_keys() {
    for (name, focus) in ELSEWHERE {
        let mut window = Window::scene("concept");
        window.copy();
        focus(&mut window);
        window.shortcut('c');
        window.shortcut('x');
        assert_eq!(window.copied(), None, "{name}");
        assert_eq!(window.ask_to_paste(), None, "{name}");
    }
    let mut window = Window::scene("concept");
    window.copy();
    window.click_on("text-input", "Name");
    window.shortcut('a');
    window.shortcut('c');
    assert_eq!(window.copied().as_deref(), Some("Forgetting curve"));
    window.shortcut('x');
    assert_eq!(window.copied().as_deref(), Some("Forgetting curve"));
    assert_eq!(window.cut_here(), 0);
    assert_eq!(window.ask_to_paste(), None);
    let request = window.ui.take_paste_requests().pop().unwrap();
    let content = ClipboardContent::new("Pasted");
    window.ui.complete_paste(request.id, Some(content));
    window.frame();
    window.press(Key::Enter);
    assert_eq!(window.selected(), Some("Pasted"));
}

#[test]
fn unrelated_concepts_pasted_together_dont_overlap() {
    let mut window = Window::scene("map");
    let memory = window.ui.state.explorer.open.clone();
    window.update(|nesso| {
        details::go(nesso, None, None);
        let long = "A name much longer than all of the others";
        let ids = ["Stress", long, "Sugar", "Light", "Water"].map(|name| {
            let created = nesso.run("concept.create", json!({ "name": name }));
            created.unwrap()["id"].as_str().unwrap().to_owned()
        });
        details::select(nesso, ids);
    });
    let text = window.copy();
    window.update(|nesso| details::go(nesso, memory, None));
    window.paste(&text);
    assert_eq!(window.here(), 13);

    let tree = window.ui.accessibility_json();
    let mut boxes: Vec<(String, [f32; 4])> = Vec::new();
    for name in window.names("concept") {
        let [x, y, w, h] = bounds(&tree, &name, &["label"]).expect("it is on the map");
        for (other, [left, top, width, height]) in &boxes {
            let apart = x + w <= *left || left + width <= x || y + h <= *top || top + height <= y;
            assert!(apart, "{name} is on {other}");
        }
        boxes.push((name, [x, y, w, h]));
    }
}

impl Window {
    pub fn cut(&mut self) -> String {
        self.shortcut('x');
        self.copied().expect("something is cut")
    }

    fn cut_here(&self) -> usize {
        clipboard::cut_here(&self.ui.state).len()
    }

    fn open(&mut self, project: &str) {
        let project = project.to_owned();
        self.update(|nesso| details::go(nesso, Some(project), None));
    }

    fn opened(&self) -> String {
        self.ui.state.explorer.open.clone().unwrap()
    }

    /// The names of the concepts of a project with what Maps saved of each, and how many of its
    /// relations are bent.
    fn on_map(&self, project: &str) -> (BTreeMap<String, Option<Fields>>, usize) {
        let document = self.document();
        let by = Some(("project", project));
        let concepts = self.records("membership", by).into_iter().map(|it| {
            let concept = document.get(it.reference("concept").unwrap()).unwrap();
            let node = self
                .records("maps.node", Some(("membership", &it.id)))
                .pop();
            let mut fields = node.map(|it| it.fields.clone());
            fields
                .iter_mut()
                .for_each(|it| drop(it.remove("membership")));
            (concept.text("name").unwrap().to_owned(), fields)
        });
        let bent = self.records("maps.curve", by).len();
        (concepts.collect(), bent)
    }
}

#[test]
fn cut_concepts_move_as_they_are_on_the_map_in_one_step() {
    let mut window = Window::scene("map");
    window.shortcut('a');
    window.scroll_down();
    window.click("Bold");
    let from = window.opened();
    let sleep = window.concept("Sleep");
    let sleep = &window.records("membership", Some(("concept", &sleep)))[0].id;
    let style = json!({ "membership": &**sleep, "color": "sky" });
    window.run("maps.style", style);
    let before = window.on_map(&from);
    let text = window.cut();
    assert_eq!(
        (window.cut_here(), window.on_map(&from)),
        (8, before.clone())
    );
    window.open_new_project();
    let to = window.opened();
    assert_eq!(window.cut_here(), 0);
    window.paste(&text);
    assert_eq!(window.ui.state.refused, None);
    assert_eq!((window.counted(), before.1), ("8 concepts".into(), 1));
    assert_eq!(window.on_map(&to), before);
    assert_eq!(window.on_map(&from).0.len(), 0);
    // An empty map is closer than they need.
    let tree = window.ui.accessibility_json();
    for name in window.names("concept") {
        let [x, _, width, _] = bounds(&tree, &name, &["label"]).expect("it is on the map");
        assert!(
            x > 260.0 && x + width < 600.0,
            "{name} is at {x}, {width} wide"
        );
    }

    // Now they are only copied.
    window.open_new_project();
    window.paste(&text);
    assert_eq!(window.on_map(&window.opened()), before);
    assert_eq!(window.on_map(&to), before);
    undo(&mut window);
    undo(&mut window);
    // The step before the last is the new project.
    undo(&mut window);
    assert_eq!(window.on_map(&to).0.len(), 0);
    assert_eq!(window.on_map(&from), before);
}

impl Window {
    /// The relations between these concepts: the names of their ends and type, and their bend.
    fn relations_between(&self, concepts: &[String]) -> Vec<(String, Option<Value>)> {
        let relations = self.records("relation", None);
        let relations = relations.iter().filter(|it| {
            let mut ends = details::ends(it);
            ends.all(|id| concepts.contains(&id.to_string()))
        });
        let relations = relations.map(|it| {
            let curve = self.records("maps.curve", Some(("relation", &it.id))).pop();
            let bend = curve.map(|it| it.fields["bend"].clone());
            (connections::ends(self.document(), it).join(" > "), bend)
        });
        let mut relations: Vec<_> = relations.collect();
        relations.sort_by(|a, b| a.0.cmp(&b.0));
        relations
    }

    /// The name, the note, and the look on the map of each of these concepts, and its place.
    fn looks(&self, concepts: &[String]) -> (Vec<[Fields; 2]>, Vec<[f64; 2]>) {
        let looks = concepts.iter().map(|id| {
            let concept = self.document().get(id).unwrap();
            let membership = self.records("membership", Some(("concept", id)));
            let open = Some(self.opened());
            let is_here =
                |it: &&Arc<Record>| it.reference("project").map(|id| id.to_string()) == open;
            let membership = &membership.iter().find(is_here).unwrap().id;
            let node = self.records("maps.node", Some(("membership", membership)));
            let mut look = node[0].fields.clone();
            look.remove("membership");
            let place = ["x", "y"].map(|field| match look.remove(field) {
                Some(Value::Number(at)) => at,
                _ => panic!("it has a place"),
            });
            ([concept.fields.clone(), look], place)
        });
        looks.unzip()
    }
}

#[test]
fn concepts_pasted_where_they_were_copied_are_new_ones_like_them() {
    let mut window = Window::scene("map-concepts");
    let [memory, sleep] = ["Memory", "Sleep"].map(|name| window.concept(name));
    let note = json!({ "id": memory, "note": "What **stays**." });
    window.run("concept.update", note);
    // The other relation between these two has a type, and is bent.
    let relation = json!({ "source": sleep, "target": memory });
    window.run("relation.create", relation);
    window.scroll_down();
    window.click("Bold");
    let membership = format!("membership:{}:{sleep}", window.opened());
    let color = json!({ "membership": membership, "color": "sky" });
    window.run("maps.style", color);

    let originals = window.ui.state.details.selected.clone();
    let (looks, places) = window.looks(&originals);
    let between = window.relations_between(&originals);
    assert_eq!(between.iter().filter(|(_, bend)| bend.is_some()).count(), 1);
    let (concepts, relations) = (window.count("concept"), window.count("relation"));
    let mut taken = window.looks(&window.concepts()).1;
    let text = window.copy();
    for i in 1..=5 {
        window.paste(&text);
        assert_eq!(window.ui.state.refused, None);
        assert_eq!(window.counted(), "4 concepts");
        assert_eq!(window.count("concept"), concepts + 4 * i);
        assert_eq!(window.count("relation"), relations + between.len() * i);
        let mut copies = window.ui.state.details.selected.clone();
        // In the order of the originals, whose names all differ.
        let name = |id: &String| window.document().get(id).unwrap().text("name").unwrap();
        let order = |id: &String| originals.iter().position(|it| name(it) == name(id));
        copies.sort_by_key(order);
        assert_eq!(window.relations_between(&copies), between);
        let (copied, at) = window.looks(&copies);
        assert_eq!(copied, looks);
        let by = [0, 1].map(|axis| at[0][axis] - places[0][axis]);
        for (at, place) in at.iter().zip(&places) {
            assert_eq!([place[0] + by[0], place[1] + by[1]], *at);
            // No name here is narrower.
            let is_on = |other: &[f64; 2]| {
                (at[0] - other[0]).abs() < 100.0 && (at[1] - other[1]).abs() < 44.0
            };
            assert!(!taken.iter().any(is_on), "{at:?} is taken");
        }
        taken.extend(at);
        // It is in view.
        let id = copies[0].clone();
        window.run("concept.update", json!({ "id": id, "name": "Last" }));
        let (x, y) = window.place("Last");
        assert!(x > 260.0 && x < 600.0 && y > 0.0 && y < 640.0, "{x}, {y}");
        undo(&mut window);
    }
    undo(&mut window);
    assert_eq!(window.count("concept"), concepts + 16);
    assert_eq!(window.count("relation"), relations + 4 * between.len());
}

#[test]
fn a_concept_that_left_joins_again_beside_the_copies_of_the_others() {
    let mut window = Window::scene("map-concepts");
    let text = window.copy();
    let sleep = window.concept("Sleep");
    let gone = json!({ "project": window.opened(), "concept": sleep });
    window.run("project.remove-concept", gone);
    let before = window.here();
    window.paste(&text);
    assert_eq!(window.ui.state.refused, None);
    assert_eq!(
        (window.here(), &*window.counted()),
        (before + 4, "4 concepts")
    );
    assert!(window.ui.state.details.selected.contains(&sleep));
    let names = window.names("concept");
    assert_eq!(names.iter().filter(|name| *name == "Sleep").count(), 1);
}

#[test]
fn what_was_cut_is_copied_only_where_it_already_moved() {
    let mut window = Window::scene("map-concepts");
    let concepts = window.count("concept");
    let text = window.cut();
    window.open_new_project();
    window.paste(&text);
    assert_eq!((window.here(), window.count("concept")), (4, concepts));
    window.paste(&text);
    assert_eq!((window.here(), window.count("concept")), (8, concepts + 4));
}

#[test]
fn a_group_without_space_goes_under_the_others_and_these_stay() {
    let mut window = Window::scene("map");
    let from = window.opened();
    window.shortcut('a');
    let text = window.copy();
    window.open_new_project();
    let to = window.opened();
    let sleep = window.concept("Sleep");
    let sleep = json!({ "project": to, "concept": sleep });
    window.run("project.add-concept", sleep);
    let light = json!({ "name": "Light", "project": to });
    window.run("concept.create", light);
    // Neither has a saved place. In widths of a concept, because the paste can zoom out.
    let apart = |window: &Window| {
        let tree = window.ui.accessibility_json();
        let [[x, y, width, _], [left, top, ..]] =
            ["Sleep", "Light"].map(|name| bounds(&tree, name, &["label"]).unwrap());
        [x - left, y - top].map(|by| (by / width * 100.0).round())
    };
    let before = apart(&window);
    window.paste(&text);
    assert_eq!(window.ui.state.refused, None);
    assert_eq!(apart(&window), before);

    let y = |project: &str, name: &str| {
        let (concepts, _) = window.on_map(project);
        match concepts[name].as_ref().unwrap()["y"] {
            Value::Number(y) => y,
            _ => panic!("it is a number"),
        }
    };
    let by = y(&to, "Memory") - y(&from, "Memory");
    assert_eq!(y(&to, "Attention") - y(&from, "Attention"), by);
    // The highest of them.
    assert!(y(&to, "Working memory") > y(&to, "Light"));
}

#[test]
fn what_is_pasted_is_in_view() {
    let mut window = Window::scene("map");
    window.shortcut('a');
    let text = window.copy();
    let paste = |window: &mut Window| {
        window.paste(&text);
        let (x, y) = window.place("Memory");
        assert!(x > 260.0 && x < 600.0 && y > 0.0 && y < 640.0, "{x}, {y}");
    };
    // The second time it is in the same place of another map, and then again in that one.
    for _ in 0..2 {
        window.open_new_project();
        let far = json!({ "project": window.opened(), "x": 5000, "y": 3000 });
        window.run("maps.create-concept", far);
        window.frame();
        paste(&mut window);
    }
    undo(&mut window);
    window.click("Show everything");
    paste(&mut window);
}

#[test]
fn a_cut_ends_with_escape_another_copy_or_another_program() {
    let mut window = Window::scene("map-concepts");
    let from = window.opened();
    let text = window.cut();
    assert_eq!(window.cut_here(), 4);
    // It clears the selection only the next time.
    window.press(Key::Escape);
    assert_eq!((window.cut_here(), &*window.counted()), (0, "4 concepts"));
    assert_eq!(window.ask_to_paste(), None);

    window.cut();
    window.copy();
    assert_eq!(window.cut_here(), 0);

    window.cut();
    window.press(Key::Escape);
    window.cut();
    window.paste("Something else");
    assert_eq!(window.cut_here(), 0);

    // In its own project it changes nothing.
    let before = window.on_map(&from);
    window.cut();
    window.click_on("label", "Sleep");
    window.paste(&text);
    assert_eq!((window.cut_here(), &*window.counted()), (0, "4 concepts"));
    assert_eq!(window.on_map(&from), before);
    // Unless they have left it since.
    window.cut();
    for name in window.names("concept") {
        let concept = window.concept(&name);
        let gone = json!({ "project": from, "concept": concept });
        window.run("project.remove-concept", gone);
    }
    assert_eq!(window.here(), 0);
    window.paste(&text);
    assert_eq!(window.here(), 4);
}

#[test]
fn a_view_that_has_stopped_pastes_nothing() {
    let mut window = with_view("throw new Error()");
    window.shortcut('a');
    let text = window.cut();
    window.open_new_project();
    window.paste(&text);
    let refused = window.ui.state.refused.clone().unwrap();
    assert!(refused.contains("has stopped"), "{refused}");
    assert_eq!(window.here(), 0);
    assert!(window.ask_to_paste().is_some());
}

#[test]
fn only_concepts_of_a_project_are_cut() {
    for scene in ["graph-concepts", "map-relations"] {
        let mut window = Window::scene(scene);
        window.shortcut('x');
        assert_eq!(window.copied(), None, "{scene}");
        window.click("More");
        assert!(!window.shows("Cut", &["menu-item"]), "{scene}");
    }
    let mut window = Window::scene("map-both");
    window.click("More");
    window.click_in_menu("Cut");
    assert_eq!(window.copied().unwrap().lines().count(), window.cut_here());
}

#[test]
fn a_view_without_on_paste_leaves_it_to_nesso() {
    let mut window = with_view("return <Scene layers={[]} />;");
    let from = window.opened();
    window.shortcut('a');
    let text = window.cut();
    window.open_new_project();
    window.paste(&text);
    assert_eq!((window.here(), window.on_map(&from).0.len()), (3, 0));
    undo(&mut window);
    assert_eq!((window.here(), window.on_map(&from).0.len()), (0, 3));
}

#[test]
fn without_on_paste_nesso_makes_the_copies() {
    let mut window = with_view("return <Scene layers={[]} />;");
    let project = window.opened();
    let [curve, spaced, working] = ["Forgetting curve", "Spaced repetition", "Working memory"]
        .map(|name| window.concept(name));
    for (source, target, kind) in [
        (&curve, &spaced, "needs"),
        (&curve, &spaced, ""),
        (&working, &curve, "limits"),
    ] {
        let relation = json!({ "source": source, "target": target, "type": kind });
        window.run("relation.create", relation);
    }
    let pair = [curve, spaced];
    let selected = pair.clone();
    window.update(|nesso| details::select(nesso, selected));
    let text = window.copy();
    window.paste(&text);
    assert_eq!((window.here(), &*window.counted()), (5, "2 concepts"));
    let copies = window.ui.state.details.selected.clone();
    let copy = window.document().get(&copies[0]).unwrap();
    assert!(copy.text("note").unwrap().starts_with("Without review"));
    let between = window.relations_between(&copies);
    assert_eq!(between.len(), 2);
    assert_eq!(between, window.relations_between(&pair));
    assert_eq!(window.count("relation"), 5);

    undo(&mut window);
    assert_eq!((window.here(), window.count("relation")), (3, 3));
    // One that has left comes back, and a cut ends without copies.
    let gone = json!({ "project": project, "concept": window.concept("Spaced repetition") });
    window.run("project.remove-concept", gone);
    window.paste(&text);
    assert_eq!((window.here(), window.count("concept")), (4, 4));
    window.shortcut('a');
    let text = window.cut();
    window.paste(&text);
    assert_eq!((window.here(), window.cut_here()), (4, 0));
}

#[test]
fn a_view_is_told_what_is_cut_and_pasted() {
    let mut window = with_view(
        r#"const label = String(context.cut.length);
        const layers = [{ type: "texts", points: [0, 0], texts: [label], color: "text" }];
        const onPaste = ({ concepts, from, cut }) => {
            throw new Error([concepts.length, from, cut]);
        };
        return <Scene layers={layers} onPaste={onPaste} />;"#,
    );
    let from = window.opened();
    window.shortcut('a');
    let text = window.cut();
    assert!(window.shows("3", &["label"]));
    window.open_new_project();
    window.paste(&text);
    let refused = window.ui.state.refused.clone().unwrap();
    assert!(refused.contains(&format!("3,{from},true")), "{refused}");
    // It is still there, to try again.
    window.open(&from);
    assert_eq!(window.cut_here(), 3);
}
