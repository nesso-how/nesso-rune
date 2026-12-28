//! Runs a scene of a plugin that is being written, for `nesso plugin test`: in a window that nobody
//! sees, on an empty document in a temporary folder.

use crate::plugins::{self, Handled};
use crate::{app, details, scenes::empty_with, settings::Settings, window::Nesso};
use nesso_host::{
    Error,
    cli::{Trial, Tried},
    display_path,
};
use rune::a11y::Action;
use rune::rune_json::Value as Tree;
use rune::{Env, Key, KeyEvent, Runtime};
use serde_json::{Map, Value as Json, json};
use std::{collections::BTreeSet, fs, path::PathBuf};

/// That of the window the first time.
const SIZE: (f32, f32) = (1100.0, 720.0);
/// The key that Rune Kit gives to everything in the window.
const ROOT: &str = "kit-root";

/// Fails if the plugin can't be enabled.
pub fn run(trial: &Trial, name: &str) -> Result<Tried, Error> {
    // One pixel per point, so that what is measured in an image is what the code says.
    let mut ui = app(Settings::default()).headless_runtime(SIZE, Env::new(false, 1.0));
    frame(&mut ui);
    let plugins = trial.others.iter().chain([&trial.files]).cloned();
    empty_with(&mut ui.state, plugins)?;
    if let Some(error) = ui.state.plugins.refusal(&trial.id) {
        return Err(error.clone());
    }
    let mut tried = Tried::default();
    tried.problem = play(&mut ui, trial, name, &mut tried.images).err();
    Ok(tried)
}

fn play(
    ui: &mut Runtime<Nesso>,
    trial: &Trial,
    name: &str,
    images: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let plugins = ui.state.plugins.clone();
    let scene = plugins.scene(&trial.files, name);
    let scene = scene.map_err(|error| error.message)?;
    let call = |nesso: &mut Nesso, function: &str| {
        let answer = nesso.change(|storage, _| plugins.run_scene(&scene, function, storage));
        answer.ok_or_else(|| refused(nesso))
    };
    let start = call(&mut ui.state, "prepare")?;
    let shown = show(ui, trial, &start);
    // Also of what went wrong.
    let saved = save(ui, trial, name, images);
    shown.and(saved)?;
    match call(&mut ui.state, "check")? {
        Json::Bool(false) => Err("check: it returned false".into()),
        _ => Ok(()),
    }
}

/// Goes where `prepare` says, and does its steps.
fn show(ui: &mut Runtime<Nesso>, trial: &Trial, start: &Json) -> Result<(), String> {
    let wrong = "prepare returns { project, view, select, steps }: the id of the project to open, \
                 and, optional, the name of a view of the plugin, the ids of the concepts and \
                 relations to select, and a list of steps";
    let known = ["project", "view", "select", "steps"];
    let start = start.as_object().filter(|it| only(it, &known));
    let start = start.ok_or(wrong)?;
    let list = |name| match start.get(name) {
        None => Some(&[][..]),
        Some(list) => list.as_array().map(Vec::as_slice),
    };
    let nesso = &mut ui.state;
    let project = start.get("project").and_then(Json::as_str).ok_or(wrong)?;
    let is_project = |id| {
        let record = nesso.document().and_then(|document| document.get(id));
        record.is_some_and(|record| *record.type_name == *"project")
    };
    if !is_project(project) {
        return Err(format!(
            "prepare: there is no project with the id {project:?}"
        ));
    }

    let own = |view: &&nesso_host::View| view.id.starts_with(&format!("{}.views.", trial.id));
    let plugins = nesso.plugins.clone();
    let mut views = plugins.views().filter(own);
    let view = match start.get("view") {
        None => views.next(),
        Some(view) => {
            let view = view.as_str().ok_or(wrong)?;
            let found = views.find(|it| it.id.ends_with(&format!(".{view}")));
            Some(found.ok_or_else(|| format!("prepare: the plugin has no view called {view:?}"))?)
        }
    };
    nesso.view = view.map(|view| view.id.clone());
    // The projects are the scene's own business, and their names could be those of buttons.
    nesso.sidebar.set_open(false);

    let selected = list("select").ok_or(wrong)?.iter().map(Json::as_str);
    let selected = selected.collect::<Option<Vec<_>>>().ok_or(wrong)?;
    let ids = selected.iter().map(|&id| id.to_owned());
    details::go(nesso, Some(project.into()), ids);
    let missing = |id: &&&str| nesso.details.selected.iter().all(|it| it != **id);
    if let Some(id) = selected.iter().find(missing) {
        return Err(format!(
            "prepare: select has {id:?}, which is neither a concept nor a relation of the project"
        ));
    }
    settle(ui, trial)?;
    for (at, step) in list("steps").ok_or(wrong)?.iter().enumerate() {
        let done = act(ui, step).and_then(|()| settle(ui, trial));
        done.map_err(|problem| format!("step {}, {step}: {problem}", at + 1))?;
    }
    Ok(())
}

fn only(fields: &Map<String, Json>, known: &[&str]) -> bool {
    fields.keys().all(|name| known.contains(&name.as_str()))
}

fn act(ui: &mut Runtime<Nesso>, step: &Json) -> Result<(), String> {
    let wrong = "a step is { click: \"the text of a button\" }, { click: id } for a shape of a \
                 Scene, { key: \"Space\" }, or { run: \"plugin.command\", params: {} }";
    let step = step.as_object().ok_or(wrong)?;
    if let Some(command) = step.get("run").and_then(Json::as_str) {
        let params = step.get("params").cloned().unwrap_or_else(|| json!({}));
        if !only(step, &["run", "params"]) {
            return Err(wrong.into());
        }
        let done = ui.state.run(command, params);
        return done.map(|_| ()).ok_or_else(|| refused(&ui.state));
    }
    match (step.len(), step.get("click"), step.get("key")) {
        (1, Some(target), _) => click(ui, target),
        (1, _, Some(Json::String(key))) => press(ui, key),
        _ => Err(wrong.into()),
    }
}

fn press(ui: &mut Runtime<Nesso>, name: &str) -> Result<(), String> {
    let mut letters = name.chars();
    let letter = match (name, letters.next(), letters.next()) {
        // It can also be for Nesso, which closes or deselects something.
        ("Escape", ..) => {
            ui.key(KeyEvent::from(Key::Escape));
            return Ok(());
        }
        ("Space", ..) => plugins::SPACE,
        (_, Some(letter), None) => letter.to_ascii_uppercase(),
        _ => return Err("a key is Space, Escape, a letter, or a digit".into()),
    };
    if plugins::handler(&ui.state, Handled::Key(letter)).is_none() {
        return Err("no button that is on screen and enabled has this shortcut".into());
    }
    ui.key(KeyEvent::from(Key::Text(letter.to_string())));
    Ok(())
}

fn click(ui: &mut Runtime<Nesso>, target: &Json) -> Result<(), String> {
    // In any order, and one id is as good as a list of one, which a map gives to its lines.
    let list = |ids: Json| match ids {
        Json::Array(ids) => ids.iter().map(Json::to_string).collect(),
        id => BTreeSet::from([id.to_string()]),
    };
    let ids = list(target.clone());
    let is_it = |id: &str| serde_json::from_str(id).is_ok_and(|id| list(id) == ids);
    if let Some([x, y]) = ui.state.camera.place(is_it) {
        ui.pointer_move(x, y);
        ui.pointer_down(x, y);
        ui.pointer_up(x, y);
        frame(ui);
        let hit = ui.state.camera.clicked().is_some_and(|id| is_it(&id));
        let problem = "something covers it, or it is no longer there";
        return hit.then_some(()).ok_or_else(|| problem.into());
    }
    let mut all = Vec::new();
    buttons(&ui.accessibility_json(), &mut all);
    let text = target.as_str().unwrap_or_default();
    // The name of an `Item` or of a `Group` goes on with its detail.
    let is_whole = |(_, name): &&(String, String)| name == text;
    let is_start = |(_, name): &&(String, String)| {
        name.strip_prefix(text)
            .is_some_and(|rest| rest.starts_with(", "))
    };
    let mut found: Vec<_> = all.iter().filter(is_whole).collect();
    if found.is_empty() {
        found = all.iter().filter(is_start).collect();
    }
    match found[..] {
        [] => {
            let names: Vec<_> = all.iter().map(|(_, name)| name.as_str()).collect();
            Err(format!(
                "nothing has this text, and no shape this id; there are: {}",
                names.join(" | ")
            ))
        }
        [(role, name)] => {
            let done = ui.accessibility_action_by_role(role, name, Action::Click, None);
            let problem = "it is disabled";
            matches!(done, Ok(true))
                .then_some(())
                .ok_or_else(|| problem.into())
        }
        _ => Err("this text is there more than once, so it isn't clear which to click".into()),
    }
}

/// The role and the name of what can be clicked.
fn buttons(node: &Tree, found: &mut Vec<(String, String)>) {
    if let (Some(role @ ("button" | "list-item")), Some(name)) =
        (node["role"].as_str(), node["name"].as_str())
    {
        found.push((role.into(), name.into()));
    }
    let children = node.as_array().or_else(|| node["children"].as_array());
    children
        .into_iter()
        .flatten()
        .for_each(|child| buttons(child, found));
}

/// Draws what the last step has changed, and says if something failed.
fn settle(ui: &mut Runtime<Nesso>, trial: &Trial) -> Result<(), String> {
    frame(ui);
    match ui.state.plugins.problem(&trial.id) {
        Some(problem) => Err(problem),
        None if ui.state.refused.is_some() => Err(refused(&ui.state)),
        None => Ok(()),
    }
}

fn refused(nesso: &Nesso) -> String {
    nesso.refused.clone().unwrap_or_default()
}

/// What the scene shows, in the light and in the dark theme.
fn save(
    ui: &mut Runtime<Nesso>,
    trial: &Trial,
    name: &str,
    images: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let Some(folder) = &trial.images else {
        return Ok(());
    };
    for (theme, dark) in [("light", false), ("dark", true)] {
        ui.state.settings.choices.dark = Some(dark);
        frame(ui);
        let path = folder.join(format!("{name}.{theme}.png"));
        let pixels = ui.capture_subtree_pixels(ROOT)?;
        let png = pixels.to_png().map_err(|error| error.to_string())?;
        let written = fs::write(&path, png);
        written.map_err(|error| format!("Can't write {}: {error}", display_path(&path)))?;
        images.push(path);
    }
    Ok(())
}

/// Some draw only once they know their size, and what appears takes a moment.
fn frame(ui: &mut Runtime<Nesso>) {
    // Changing the state from here doesn't draw it.
    ui.state.handle.update(|_, _| {});
    for _ in 0..5 {
        ui.frame(0.1);
    }
}
