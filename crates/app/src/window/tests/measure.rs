//! How long the slowest things take, on a made-up document of 2,000 concepts. Not a check: times
//! change from one computer to another. `ARCHITECTURE.md` says how to run it.

use super::*;
use nesso_host::import;

const CONCEPTS: usize = 2_000;
const PROJECTS: usize = 20;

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
    let mut times = [const { Vec::new() }; 5];

    for i in 0..10 {
        let document = folder.0.join(i.to_string());
        let (mut window, _) = open(&document);
        let start = Instant::now();
        let import = import::read(&file).unwrap();
        times[3].push(start.elapsed());
        times[4].push(window.time(|ui| {
            ui.state.handle.update(|nesso, _| {
                nesso.change(|storage, person| storage.import(import, person).map(|()| json!({})));
            });
        }));
        close(window);
        // The first opening also makes the daily backup.
        close(open(&document).0);

        let (mut window, time) = open(&document);
        times[0].push(time);
        window.click_on("multiline-text-input", "Note");
        for _ in 0..20 {
            times[1].push(window.time(|ui| ui.key(letter("a"))));
        }
        let written = "a".repeat(20);
        assert!(notes(&window).iter().any(|note| note.contains(&written)));
        window.press(Key::Command('k'), command());
        for text in ["m", "e", "m", "o", "r", "y"] {
            times[2].push(window.time(|ui| ui.key(letter(text))));
        }
        close(window);
    }

    let names = [
        "Open the document",
        "Write a letter in a note",
        "Write a letter in the search",
        "Read a backup",
        "Add what it holds",
    ];
    println!("{:30}{:>10}{:>10}", "milliseconds", "median", "slowest");
    for (name, mut times) in names.into_iter().zip(times) {
        times.sort();
        let [median, slowest] =
            [times.len() / 2, times.len() - 1].map(|i| 1000.0 * times[i].as_secs_f64());
        println!("{name:30}{median:10.1}{slowest:10.1}");
    }
}

impl Window {
    /// Until the change is drawn, except for what the graphics card does.
    fn time(&mut self, change: impl FnOnce(&mut Runtime<Nesso>)) -> Duration {
        self.time += 0.1;
        let start = Instant::now();
        change(&mut self.ui);
        self.ui.frame(self.time);
        let time = start.elapsed();
        self.frame();
        time
    }
}

fn letter(text: &str) -> KeyEvent {
    let (key, mods) = (Key::Text(text.into()), Mods::default());
    KeyEvent { key, mods }
}

/// With a project open and one of its concepts selected, if there are any.
fn open(document: &Path) -> (Window, Duration) {
    let (mut window, document) = (Window::new(), document.to_owned());
    let time = window.time(|ui| {
        ui.state.handle.update(move |nesso, _| {
            let storage = load(&document, Start::Document, |_| {}).ok().unwrap();
            let memberships = storage.document().list("membership", &Fields::new());
            let first = memberships.unwrap().first().cloned();
            let id = |end| Some(first.as_ref()?.reference(end)?.to_string());
            nesso.explorer.open = id("project");
            nesso.details.selected = id("concept");
            nesso.phase = Phase::Open(storage);
            nesso.show();
        });
    });
    (window, time)
}

fn close(mut window: Window) {
    assert!(window.ui.request_quit(QuitReason::SessionEnd) == QuitResponse::Quit);
}

/// A concept has two relations, normally one of them inside its project.
fn backup() -> Json {
    let id = |i: usize| json!({ "@id": format!("urn:c:{}", i % CONCEPTS) });
    let kind = json!({ "@id": "urn:t", "@type": "rdf:Property", "rdfs:label": "causes" });
    let concepts = (0..CONCEPTS).map(|i| {
        let words = ["Memory", "Sleep", "Habit", "Method", "Energy"];
        let name = format!("{} {} {i}", words[i % 5], words[i / 5 % 5]);
        let mut concept = id(i);
        concept["rdfs:comment"] = json!(format!("What **{name}** means. ").repeat(8));
        concept["rdfs:label"] = json!(name);
        concept["urn:t"] = json!([id(i + 1), id(i * 13 + 5)]);
        concept
    });
    let maps = (0..PROJECTS).map(|project| {
        let ours = (0..CONCEPTS).filter(|i| i * PROJECTS / CONCEPTS == project);
        let members = ours.map(|i| json!({ "id": format!("urn:c:{i}") }));
        let name = format!("Project {project}");
        json!({ "id": name, "name": name, "members": members.collect::<Vec<_>>() })
    });
    let graph = [kind].into_iter().chain(concepts).collect::<Vec<_>>();
    let maps = maps.collect::<Vec<_>>();
    json!({ "format": "nesso-backup", "version": 2, "createdAt": "2026-12-22T09:15:00Z",
        "records": { "document": { "version": 13,
            "graph": { "schemaVersion": 4, "@graph": graph },
            "workspace": { "mapGroups": [], "pinnedMapIds": [], "maps": maps },
        } },
    })
}
