//! How long the slowest things take, on a made-up document of 2,000 concepts. Not a check: times
//! change from one computer to another. `ARCHITECTURE.md` says how to run it.

use super::{components::says, *};
use crate::filter::{Mark, Part};
use nesso_core::Value;
use nesso_host::import;
use rune::ClipboardContent;

const CONCEPTS: usize = 2_000;
const PROJECTS: usize = 10;

#[test]
#[ignore = "it only measures"]
fn measure() {
    if cfg!(debug_assertions) {
        panic!("a debug build is many times slower; add --release");
    }
    let folder = Folder::new("measure");
    fs::create_dir_all(&folder.0).unwrap();
    let file = folder.0.join("backup.json");
    fs::write(&file, backup().to_string()).unwrap();
    let mut times = Times::default();

    for i in 0..2 {
        let document = folder.0.join(i.to_string());
        let (mut window, _) = open(&document);
        let start = Instant::now();
        let import = import::read(&file).unwrap();
        times.of("Read a backup").push(start.elapsed());
        times.of("Add what it holds").push(window.time(|ui| {
            ui.state.handle.update(|nesso, _| {
                nesso.change(|storage, person| storage.import(import, person).map(|()| json!({})));
            });
        }));
        window.quit();
        // The first opening also makes the daily backup.
        open(&document).0.quit();

        let (mut window, time) = open(&document);
        times.of("Open the document").push(time);
        window.click_on("multiline-text-input", "Note");
        for _ in 0..20 {
            times
                .of("Write a letter in a note")
                .push(window.time(|ui| ui.key(letter("a"))));
        }
        let written = "a".repeat(20);
        assert!(notes(&window).iter().any(|note| note.contains(&written)));
        window.shortcut('k');
        for text in ["m", "e", "m", "o", "r", "y"] {
            times
                .of("Write a letter in the search")
                .push(window.time(|ui| ui.key(letter(text))));
        }
        window.press(Key::Escape);
        let tree = window.ui.accessibility_json();
        let concepts = window.ui.state.details.concepts.iter();
        let names = concepts.map(|concept| concept.text("name").unwrap().to_owned());
        // Not one under a panel.
        let shown = |name: &String| {
            let place = find(&tree, name, &["label"]);
            place.is_some_and(|(x, _)| (300.0..500.0).contains(&x))
        };
        let mut names = names.filter(shown).collect::<Vec<_>>().into_iter();
        let name = names.next().unwrap();
        let (x, y) = window.hold(&name, (10.0, 10.0));
        for i in 1..=20 {
            times
                .of("Drag one of 200 concepts")
                .push(window.time(|ui| ui.pointer_move(x + i as f32, y)));
        }
        assert!((window.place(&name).0 - x - 20.0).abs() < 1.0);
        window.ui.pointer_up(x + 20.0, y);
        window.frame();
        for name in names.take(10) {
            let (x, y) = window.place(&name);
            window.ui.pointer_move(x, y);
            window.ui.pointer_down(x, y);
            window.frame();
            times
                .of("Select one of 200 concepts")
                .push(window.time(|ui| ui.pointer_up(x, y)));
            assert_eq!(window.selected(), Some(&*name));
        }
        let (key, mods) = (Key::Command('a'), command());
        times
            .of("Select all 200 concepts")
            .push(window.time(|ui| ui.key(KeyEvent { key, mods })));
        window.frame();
        let (x, y) = window.hold(&name, (10.0, 10.0));
        for i in 1..=20 {
            times
                .of("Drag all 200 concepts")
                .push(window.time(|ui| ui.pointer_move(x + i as f32, y)));
        }
        times
            .of("Drop them")
            .push(window.time(|ui| ui.pointer_up(x + 20.0, y)));
        assert_eq!(window.ui.state.refused, None);
        assert!((window.place(&name).0 - x - 20.0).abs() < 1.0);
        times.of("Make them bold").push(window.make_bold());
        window.open_picker("No color");
        let (left, top) = window.hold_at(window.square(), (10.0, 10.0));
        for i in 1..=20 {
            times
                .of("Try a color on them")
                .push(window.time(|ui| ui.pointer_move(left + i as f32, top)));
        }
        times
            .of("Give it to them")
            .push(window.time(|ui| ui.pointer_up(left + 20.0, top)));
        assert_eq!(window.ui.state.refused, None);
        window.press(Key::Escape);
        window.press(Key::Escape);
        for i in 0..20 {
            let wheel = rune::WheelEvent::new(0.0, [-20.0, 20.0][i % 2]).at(x, y);
            times
                .of("Zoom the map of 200 concepts")
                .push(window.time(|ui| ui.wheel_event(wheel)));
        }
        times
            .of("Change 500 concepts from a script")
            .push(window.time(|ui| ui.state.handle.update(|nesso, _| change_many(nesso))));
        let changed = window.document().list("concept", &Fields::new()).unwrap();
        let changed = changed
            .iter()
            .filter(|it| it.text("note") == Some("Changed"));
        assert_eq!(changed.count(), 500);
        window.shortcut('a');
        let text = window.cut();
        window.open_new_project();
        // The second time they are there, so it makes copies.
        for (time, here) in [
            ("Paste 200 concepts that are cut", 200),
            ("Paste copies of them", 400),
        ] {
            let request = window.ask_to_paste().unwrap();
            times.of(time).push(window.time(|ui| {
                ui.complete_clipboard_read(request, ClipboardContent::new(&text));
            }));
            assert_eq!(window.ui.state.refused, None);
            assert_eq!((window.here(), &*window.counted()), (here, "200 concepts"));
        }
        undo(&mut window);
        window.update(open_without_places);
        times
            .of("Make them bold without saved places")
            .push(window.make_bold());
        window.update(make_boxes);
        let details = &window.ui.state.details;
        let pair = details.concepts.iter();
        let pair = pair.filter(|it| details.selected.contains(&it.id.to_string()));
        let pair: Vec<_> = pair.map(|it| it.text("name").unwrap().to_owned()).collect();
        // Near enough to click between them.
        let (x, y) = window.place(&pair[0]);
        window
            .ui
            .wheel_event(rune::WheelEvent::new(0.0, 1800.0).at(x, y));
        window.frame();
        let ((x, top), (_, bottom)) = (window.place(&pair[0]), window.place(&pair[1]));
        window.press(Key::Escape);
        window.click_at((x - 40.0, (top + bottom) / 2.0));
        assert_eq!(window.counted(), "2 concepts");
        window.press(Key::Escape);
        window.click("Show everything");
        for time in ["Drag one, on a map with boxes", "Drag all of them there"] {
            let (x, y) = window.hold(&pair[0], (10.0, 10.0));
            for i in 1..=20 {
                times
                    .of(time)
                    .push(window.time(|ui| ui.pointer_move(x + i as f32, y)));
            }
            window.release((x + 20.0, y));
            window.shortcut('a');
        }
        window.open_graph();
        for _ in 0..20 {
            times.of("Move the graph of all").push(window.time(|_| {}));
        }
        window.update(|nesso| {
            let projects = nesso.graph.places.projects.iter().take(3);
            let ids: Vec<_> = projects.map(|place| place.id.clone()).collect();
            for id in ids {
                let part = Part::Project(Some(id));
                nesso.graph.filter.toggle(part, Mark::Included);
            }
        });
        for _ in 0..20 {
            times
                .of("Move it with 3 projects included")
                .push(window.time(|_| {}));
        }
        assert!(window.ui.state.graph.layout.is_moving());
        window.update(|nesso| {
            while nesso.graph.layout.is_moving() {
                nesso.graph.layout.step();
            }
        });
        // Not the one whose concepts were cut.
        let others = window.ui.state.graph.places.projects.iter().skip(3);
        let others = others.filter(|place| place.concepts.len() == 200).take(2);
        let rows = others.map(|place| format!("{}, 200 concepts", place.name));
        let rows: Vec<_> = rows.map(|row| window.find(&row, BUTTONS)).collect();
        for i in 0..20 {
            let (x, y) = rows[i % 2];
            times
                .of("Preview another project there")
                .push(window.time(|ui| ui.pointer_move(x, y)));
        }
        window.update(rate_many);
        window.click_on("tab", "Review");
        window.click("Start");
        for _ in 0..10 {
            times
                .of("Show an answer, with 5,000 ratings")
                .push(window.time(|ui| ui.key(letter(" "))));
            times
                .of("Rate it")
                .push(window.time(|ui| ui.key(letter("3"))));
        }
        assert!(says(&window).contains("10 left"));
        window.quit();
    }

    println!("{:36}{:>10}{:>10}", "milliseconds", "median", "slowest");
    for (name, mut times) in times.0 {
        times.sort();
        let [median, slowest] =
            [times.len() / 2, times.len() - 1].map(|i| 1000.0 * times[i].as_secs_f64());
        println!("{name:36}{median:10.1}{slowest:10.1}");
    }
}

/// Those of each thing measured, in the order in which they first come.
#[derive(Default)]
struct Times(Vec<(&'static str, Vec<Duration>)>);

impl Times {
    fn of(&mut self, name: &'static str) -> &mut Vec<Duration> {
        let known = self.0.iter().position(|(it, _)| *it == name);
        let at = known.unwrap_or_else(|| {
            self.0.push((name, Vec::new()));
            self.0.len() - 1
        });
        &mut self.0[at].1
    }
}

impl Window {
    /// Until the change is drawn, except for what the graphics card does.
    fn time(&mut self, change: impl FnOnce(&mut Runtime<Nesso>)) -> Duration {
        let start = Instant::now();
        change(&mut self.ui);
        self.ui.frame(0.1);
        let time = start.elapsed();
        self.frame();
        time
    }

    /// The 200 concepts selected.
    fn make_bold(&mut self) -> Duration {
        let bold = |window: &Self| {
            let bold = Fields::from([("bold".into(), Value::Bool(true))]);
            window.document().list("maps.node", &bold).unwrap().len()
        };
        let before = bold(self);
        self.scroll_down();
        let (x, y) = self.find("Bold", BUTTONS);
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        let time = self.time(|ui| ui.pointer_up(x, y));
        assert_eq!(self.ui.state.refused, None);
        assert_eq!(bold(self), before + CONCEPTS / PROJECTS);
        time
    }
}

fn change_many(nesso: &mut Nesso) {
    let plugins = nesso.plugins.clone();
    let Phase::Open(storage) = &mut nesso.phase else {
        panic!("it isn't open")
    };
    let agent = Caller {
        author: Author::Agent("claude".into()),
        permissions: Permissions::All,
        visit: None,
    };
    let code = "nesso.apply(nesso.list('concept').slice(0, 500)
        .map(({ id }) => ({ update: id, fields: { note: 'Changed' } })))";
    plugins.run_script(code, &agent, storage).unwrap();
    details::show_changes(nesso);
}

/// 500 concepts 10 times each, and opens a project that has some.
fn rate_many(nesso: &mut Nesso) {
    let memberships = nesso.document().unwrap().list("membership", &Fields::new());
    let memberships = memberships.unwrap();
    let id = |i: usize, end| memberships[i].reference(end).unwrap().to_string();
    let (concepts, project): (Vec<_>, _) = (
        (0..500).map(|i| id(i, "concept")).collect(),
        id(0, "project"),
    );
    for i in 0..10 {
        for concept in &concepts {
            let at = crate::window::now() - (400 - i * 30) * 24 * 60 * 60_000;
            // The last is always "again", so all of them are due.
            let rating = json!({ "concept": concept, "rating": 3 - i % 2 * 2, "at": at });
            nesso.run("review.rate", rating);
        }
    }
    details::go(nesso, Some(project), None);
}

/// Another project with the same concepts, all selected.
fn open_without_places(nesso: &mut Nesso) {
    let concepts = nesso.details.concepts.iter();
    let concepts: Vec<_> = concepts.map(|concept| concept.id.to_string()).collect();
    let project = "a0000000-0000-4000-8000-000000000000";
    nesso.run(
        "project.create",
        json!({ "id": project, "name": "Another" }),
    );
    for concept in &concepts {
        let params = json!({ "project": project, "concept": concept });
        nesso.run("project.add-concept", params);
    }
    details::go(nesso, Some(project.into()), None);
    details::select(nesso, concepts);
}

/// Moves its concepts so that 44 pairs, each related to another concept, have a box. Selects the
/// first pair.
fn make_boxes(nesso: &mut Nesso) {
    let size = CONCEPTS / PROJECTS;
    let mut pairs = Vec::new();
    for i in (0..size).step_by(2) {
        let pair = [i + 1, (i * 13 + 5) % size];
        if pair[0] != pair[1] && !pair.iter().any(|i| pairs.contains(i)) {
            pairs.extend(pair);
        }
    }
    let project = Value::Ref(nesso.explorer.open.clone().unwrap().into());
    let project = Fields::from([("project".into(), project)]);
    let memberships = nesso.document().unwrap().list("membership", &project);
    let mut first = Vec::new();
    for membership in memberships.unwrap() {
        let concept = membership.reference("concept").unwrap();
        let name = nesso.document().unwrap().get(concept).unwrap();
        let number = name.text("name").unwrap().rsplit(' ').next().unwrap();
        let number = number.parse::<usize>().unwrap() % size;
        let place = pairs.iter().position(|it| *it == number);
        let (x, y) = match place {
            Some(at) => (at / 2 % 10 * 200, at / 20 * 160 + at % 2 * 60),
            None => (number % 15 * 200, 1000 + number / 15 * 88),
        };
        if place.is_some_and(|at| at < 2) {
            first.push(concept.to_string());
        }
        let params = json!({ "membership": membership.id.to_string(), "x": x, "y": y });
        nesso.run("maps.move", params);
    }
    details::select(nesso, first);
    nesso.camera.refit();
}

fn letter(text: &str) -> KeyEvent {
    let (key, mods) = (Key::Text(text.into()), Mods::default());
    KeyEvent { key, mods }
}

/// With a project of 200 concepts open and one of them selected, if there are any.
fn open(document: &Path) -> (Window, Duration) {
    let (mut window, document) = (Window::new(), document.to_owned());
    let time = window.time(|ui| {
        ui.state.handle.update(move |nesso, _| {
            let storage = load(&document, Start::Document, |_| {}).ok().unwrap();
            let memberships = storage.document().list("membership", &Fields::new());
            let first = memberships.unwrap().first().cloned();
            let id = |end| Some(first.as_ref()?.reference(end)?.to_string());
            nesso.explorer.open = id("project");
            nesso.details.selected.extend(id("concept"));
            nesso.phase = Phase::Open(storage);
            nesso.start(crate::plugins::bundled());
        });
    });
    (window, time)
}

/// In a project of 200 concepts there are about 300 relations; the others go outside.
fn backup() -> Json {
    let id = |i: usize| json!({ "@id": format!("urn:c:{}", i % CONCEPTS) });
    let kinds = [("urn:t", "causes"), ("urn:u", "is an example of")];
    let kinds =
        kinds.map(|(id, name)| json!({ "@id": id, "@type": "rdf:Property", "rdfs:label": name }));
    let concepts = (0..CONCEPTS).map(|i| {
        let words = ["Memory", "Sleep", "Habit", "Method", "Energy"];
        let name = format!("{} {} {i}", words[i % 5], words[i / 5 % 5]);
        let mut concept = id(i);
        concept["rdfs:comment"] = json!(format!("What **{name}** means. ").repeat(8));
        concept["rdfs:label"] = json!(name);
        let size = CONCEPTS / PROJECTS;
        let other = [i - i % size + (i * 13 + 5) % size, i * 13 + 5][i % 2];
        concept[["urn:t", "urn:u"][i % 3 / 2]] = json!([id(i + 1), id(other)]);
        concept
    });
    let maps = (0..PROJECTS).map(|project| {
        let ours = (0..CONCEPTS).filter(|i| i * PROJECTS / CONCEPTS == project);
        let members = ours.clone().map(|i| {
            let position = json!({ "x": i % 15 * 200, "y": i / 15 * 88 });
            json!({ "id": format!("urn:c:{i}"), "position": position })
        });
        let bends = ours.step_by(10).map(|i| {
            let (source, target) = (format!("urn:c:{i}"), format!("urn:c:{}", i + 1));
            let predicate = ["urn:t", "urn:u"][i % 3 / 2];
            json!({ "source": source, "predicate": predicate, "target": target, "bend": 0.2 })
        });
        let name = format!("Project {project}");
        json!({ "id": name, "name": name, "members": members.collect::<Vec<_>>(),
            "relationBends": bends.collect::<Vec<_>>() })
    });
    let graph = kinds.into_iter().chain(concepts).collect::<Vec<_>>();
    let maps = maps.collect::<Vec<_>>();
    json!({ "format": "nesso-backup", "version": 2, "createdAt": "2026-12-22T09:15:00Z",
        "records": { "document": { "version": 13,
            "graph": { "schemaVersion": 4, "@graph": graph },
            "workspace": { "mapGroups": [], "pinnedMapIds": [], "maps": maps },
        } },
    })
}
