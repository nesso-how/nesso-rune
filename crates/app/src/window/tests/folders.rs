//! Plugins in a folder, which a command in a terminal loads in the window.

use super::{agents::terminal, components::says, *};

/// Plugins being written.
struct Plugin(Folder);

impl Plugin {
    /// Its command, `plan test`, answers this.
    fn new(name: &str, answer: &str) -> Self {
        let plugin = Self(Folder::new(name));
        fs::create_dir_all(&plugin.0.0).unwrap();
        plugin.write(&["concept"], answer);
        plugin
    }

    fn write(&self, write: &[&str], answer: &str) {
        let package = json!({ "nesso": {
            "api": "0.1", "id": "plan", "label": "Plan", "write": write,
            "commands": { "test": { "label": "Test" } },
        } });
        let code = format!("exports.commands = {{ test: () => {answer} }}");
        fs::write(self.0.0.join("package.json"), package.to_string()).unwrap();
        fs::write(self.0.0.join("init.js"), code).unwrap();
    }

    fn folder(&self) -> String {
        let folder = fs::canonicalize(&self.0.0).unwrap();
        folder.into_os_string().into_string().unwrap()
    }
}

/// Where claude can edit.
fn start(name: &str) -> (Folder, Window) {
    let folder = Folder::new(name);
    fs::create_dir_all(&folder.0).unwrap();
    fs::write(
        folder.0.join("settings.json"),
        r#"{ "agents": { "claude": "edit" } }"#,
    )
    .unwrap();
    let window = reopen(&folder);
    (folder, window)
}

fn reopen(folder: &Folder) -> Window {
    let mut window = Window::new();
    let settings = Settings::new(crate::settings::read(&folder.0).0, Vec::new());
    window.ui.state = Nesso::new(window.ui.state.handle.clone(), settings);
    window.ui.state.open(Ok(folder.0.clone()), &Json::Null);
    window.wait_open();
    window
}

const LOAD: &str = "Load the plugin “Plan”?";

fn dev(folder: &Folder, args: &[&str]) -> thread::JoinHandle<nesso_host::cli::Answer> {
    let args = [&["plugin", "dev", "--as", "claude"], args].concat();
    terminal(folder, &args)
}

impl Window {
    /// Loads a plugin that needs an answer.
    fn dev(&mut self, folder: &Folder, plugin: &Plugin, answer: &str) -> Result<String, String> {
        let command = dev(folder, &[&plugin.folder()]);
        self.wait(|nesso| {
            let mut requests = nesso.folders.requests.iter();
            requests.any(|(_, phase)| matches!(phase, crate::agents::Phase::Asked(_)))
        });
        self.frame();
        assert!(says(self).contains(LOAD));
        self.click(answer);
        self.answer_to(command)
    }

    /// The same without a question.
    fn dev_again(&mut self, folder: &Folder, args: &[&str]) -> Result<String, String> {
        let answer = self.answer_to(dev(folder, args));
        assert!(!says(self).contains(LOAD));
        answer
    }

    /// What its command answers, also to a terminal.
    fn plan(&mut self, folder: &Folder) -> Result<String, String> {
        self.answer_to(terminal(folder, &["plan", "test", "--as", "claude"]))
    }
}

fn settings(folder: &Folder) -> Json {
    serde_json::from_slice(&fs::read(folder.0.join("settings.json")).unwrap()).unwrap()
}

#[test]
fn a_plugin_loads_once_agreed_and_each_time_it_changes() {
    let (folder, mut window) = start("folder-loads");
    let plugin = Plugin::new("folder-loads-plugin", "1");
    let at = plugin.folder();
    window.dev(&folder, &plugin, "Load").unwrap();
    assert_eq!(window.plan(&folder), Ok("1".into()));
    let agreed = json!({ "folder": at, "read": ["concept"], "write": ["concept"] });
    assert_eq!(settings(&folder)["plugins"], json!({ "plan": agreed }));

    plugin.write(&[], "2");
    window.dev_again(&folder, &[&at]).unwrap();
    assert_eq!(window.plan(&folder), Ok("2".into()));
    plugin.write(&[], "null.x }");
    let error = window.dev_again(&folder, &[&at]).unwrap_err();
    assert!(error.contains("The version from before"), "{error}");
    // A change of language makes them all again, without reading the folder.
    window.update(|nesso| crate::settings::choose(nesso, "language", json!("en")));
    window.wait(|nesso| nesso.settings.saving.is_empty());
    assert_eq!(window.plan(&folder), Ok("2".into()));

    // It wants more, and the person doesn't.
    plugin.write(&["concept", "relation"], "3");
    let error = window.dev(&folder, &plugin, "Don't load").unwrap_err();
    assert!(error.contains("don't try again"), "{error}");
    window.dev_again(&folder, &[&at]).unwrap_err();
    assert_eq!(window.plan(&folder), Ok("2".into()));
    window.quit();

    // Reopened, it is loaded only if it wants no more, and it can ask again.
    let mut window = reopen(&folder);
    let why = window.ui.state.refused.clone().unwrap();
    assert!(why.contains("now wants more than you agreed to"), "{why}");
    window.dev(&folder, &plugin, "Load").unwrap();
    assert_eq!(window.plan(&folder), Ok("3".into()));
    window.quit();
    let mut window = reopen(&folder);
    assert_eq!(window.ui.state.refused, None);
    assert_eq!(window.plan(&folder), Ok("3".into()));

    window.dev_again(&folder, &["--stop", "plan"]).unwrap();
    assert_eq!(settings(&folder)["plugins"], json!({}));
    assert!(!window.ui.state.plugins.about.iter().any(|it| it.in_folder));
    window.plan(&folder).unwrap_err();
    window.quit();
}

#[test]
fn what_the_person_agrees_to_is_what_they_read() {
    let (folder, mut window) = start("folder-reads");
    let plugin = Plugin::new("folder-reads-plugin", "1");
    let at = plugin.folder();
    let first = dev(&folder, &[&at]);
    let waiting = |window: &mut Window, expected| {
        window.wait(|nesso| match nesso.folders.requests.first() {
            Some((_, crate::agents::Phase::Asked(waiting))) => waiting.len() == expected,
            _ => false,
        });
        window.frame();
        window.ui.accessibility_json().to_string()
    };
    waiting(&mut window, 1);
    plugin.write(&["concept", "relation"], "2");
    let second = dev(&folder, &[&at]);
    let said = waiting(&mut window, 2);
    assert!(said.contains(r"Changes: concepts\n"), "{said}");
    window.click("Load");
    window.answer_to(first).unwrap();
    // The second wants more, so it has its own question.
    let said = waiting(&mut window, 1);
    assert!(said.contains("Changes: concepts, relations"), "{said}");
    assert_eq!(window.plan(&folder), Ok("1".into()));
    window.click("Load");
    window.answer_to(second).unwrap();
    assert_eq!(window.plan(&folder), Ok("2".into()));
    window.quit();
}

#[test]
fn a_plugin_in_a_folder_is_turned_off_and_removed_in_the_settings() {
    let (folder, mut window) = start("folder-off");
    let plugin = Plugin::new("folder-off-plugin", "1");
    let at = plugin.folder();
    window.dev(&folder, &plugin, "Load").unwrap();
    let saved = |window: &mut Window| {
        window.wait(|nesso| nesso.settings.saving.is_empty());
        window.frame();
        settings(&folder)["plugins"].clone()
    };
    window.click("Settings");
    window.click_on("list-item", "Plugins");
    window.click_on("switch", "Plan");
    assert_eq!(saved(&mut window)["plan"]["on"], json!(false));
    // Only the person turns it on again.
    for answer in [window.dev_again(&folder, &[&at]), window.plan(&folder)] {
        let error = answer.unwrap_err();
        assert!(error.contains("plugin-off"), "{error}");
    }
    window.click_on("switch", "Plan");
    let agreed = json!({ "folder": at, "read": ["concept"], "write": ["concept"] });
    assert_eq!(saved(&mut window), json!({ "plan": agreed }));
    assert_eq!(window.plan(&folder), Ok("1".into()));
    window.click("Remove Plan");
    assert_eq!(saved(&mut window), json!({}));
    assert!(!window.shows("Plan", &["switch"]));
    window.quit();
}

#[test]
fn a_plugin_agreed_to_too_late_can_be_removed() {
    let (folder, mut window) = start("folder-late");
    let plugin = Plugin::new("folder-late-plugin", "1");
    window.ui.state.agents.patience = Some(Duration::ZERO);
    let error = window.answer_to(dev(&folder, &[&plugin.folder()]));
    let error = error.unwrap_err();
    assert!(error.contains("hasn't answered yet"), "{error}");
    window.click("Load");
    window.wait(|nesso| !nesso.settings.choices.folders.is_empty());
    // Nothing has loaded it, so only its id is known.
    window.click("Settings");
    window.click_on("list-item", "Plugins");
    window.click("Remove plan");
    window.wait(|nesso| nesso.settings.choices.folders.is_empty());
    assert_eq!(settings(&folder)["plugins"], json!({}));
    window.quit();
}

#[test]
fn a_command_that_waits_for_a_plugin_does_not_go_to_the_document_restored() {
    let (folder, mut window) = start("folder-restore");
    let plugin = Plugin::new("folder-restore-plugin", "1");
    let command = dev(&folder, &[&plugin.folder()]);
    let waiting = |nesso: &Nesso| match nesso.folders.requests.first() {
        Some((_, crate::agents::Phase::Asked(waiting))) => waiting.first().map(|(it, _)| *it),
        _ => None,
    };
    window.wait(|nesso| waiting(nesso).is_some());
    let first = waiting(&window.ui.state);
    window.restore(&folder, "folder-restore-copy");
    // Its terminal tries again, on the document of now.
    window.wait(|nesso| waiting(nesso).is_some_and(|it| Some(it) != first));
    window.frame();
    window.click("Load");
    window.answer_to(command).unwrap();
    window.quit();
}

#[test]
fn an_answer_that_cannot_be_saved_is_told_apart() {
    let (folder, mut window) = start("folder-unsaved");
    let plugin = Plugin::new("folder-unsaved-plugin", "1");
    let command = dev(&folder, &[&plugin.folder()]);
    window.wait(|nesso| !nesso.folders.requests.is_empty());
    window.frame();
    fs::write(folder.0.join("settings.json"), "{ theme").unwrap();
    window.click("Load");
    let error = window.answer_to(command).unwrap_err();
    assert!(error.contains("couldn't save"), "{error}");
    window.quit();
}

#[test]
fn a_failure_at_opening_is_forgotten_once_the_plugin_loads() {
    let (folder, mut window) = start("folder-failure");
    let plugin = Plugin::new("folder-failure-plugin", "1");
    let at = plugin.folder();
    window.dev(&folder, &plugin, "Load").unwrap();
    window.quit();
    for unrelated in [false, true] {
        plugin.write(&[], "null.x }");
        let mut window = reopen(&folder);
        assert!(window.ui.state.refused.is_some());
        let other = unrelated.then(|| "why".to_owned());
        if unrelated {
            window.ui.state.refused.clone_from(&other);
        }
        plugin.write(&[], "2");
        window.dev_again(&folder, &[&at]).unwrap();
        assert_eq!(window.ui.state.refused, other);
        window.quit();
    }
}
