//! The plugins in a folder of this computer. A command loads one in the window, after the person has
//! agreed to its folder and to what it can do.

use crate::{
    agents::{Effect, Event, Phase, answer, attempt, run, step},
    backups::in_home,
    commands, details,
    messages::{About, explain},
    plugins::icon,
    settings,
    window::{self, Nesso},
};
use nesso_core::Types;
use nesso_host::{
    Agreed, Error, Sources,
    cli::{Access, Candidate, Waiting},
};
use nesso_ui::components::toast::{Toast, Tone, toast};
use nesso_ui::{Theme, language, t};
use rune::Tx;
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, rc::Rc};

#[derive(Default)]
pub struct Folders {
    /// What each was last found to have, by id: only opening the document or a command reads it.
    pub files: BTreeMap<String, Result<Sources, Error>>,
    /// By plugin, as the person sees it, in the order they came.
    pub requests: Vec<(Candidate, Phase<Waiting, Agreed>)>,
}

/// Loads this plugin, which the command asks for, or first asks the person.
pub fn load(nesso: &mut Nesso, command: Waiting, plugin: Candidate, tx: &mut Tx) {
    let refusal = |nesso: &Nesso, id: &str| {
        let refusal = nesso.plugins.refusal(id);
        refusal.map(|error| explain(error, About::Document))
    };
    let before = refusal(nesso, &plugin.id);
    let window::Phase::Open(storage) = &mut nesso.phase else {
        return;
    };
    let plugins = Rc::get_mut(&mut nesso.plugins).expect("shared only while a command runs");
    let before_load = storage.changes();
    let loaded = command.load(&plugin, &nesso.settings.choices, plugins, storage);
    match loaded {
        Ok(false) if storage.changes() != before_load => {
            nesso.done = None;
            details::show_changes(nesso);
        }
        Ok(false) => {}
        Ok(true) => {
            let Candidate { id, files, .. } = plugin;
            // The new version can ask for something else.
            if let commands::Phase::Asking(asking) = &nesso.commands.phase
                && asking.command.id.starts_with(&format!("{id}."))
            {
                commands::handle(nesso, commands::Event::Close, tx);
            }
            // Why it failed when Nesso opened isn't true any more.
            if before.is_some() && nesso.refused == before {
                nesso.refused = refusal(nesso, &id);
            }
            nesso.folders.files.insert(id, Ok(files));
            details::show_changes(nesso);
        }
        Err(command) => {
            let id = plugin.id.clone();
            let requests = &mut nesso.folders.requests;
            match requests.iter_mut().find(|(shown, _)| shown.id == id) {
                // More than what the person is reading waits for the next question.
                Some((shown, Phase::Asked(_))) if !plugin.wants.is_within(&shown.wants) => {}
                Some((shown, _)) => *shown = plugin,
                None => requests.push((plugin, Phase::Quiet)),
            }
            let late = id.clone();
            let attempt = attempt(nesso, move |nesso, attempt, tx| {
                on_event(nesso, &late, Event::GiveUp(attempt), tx);
            });
            on_event(nesso, &id, Event::Ask(attempt, command), tx);
        }
    }
}

/// Forgets the plugin with this id, for a command.
pub fn stop(nesso: &mut Nesso, command: Waiting, id: &str) {
    if let Some(command) = command.stop(id, &nesso.settings.choices) {
        let value = json!({ id: Json::Null });
        settings::choose_and(nesso, "plugins", value, |_, saved, _| {
            command.stopped(saved);
        });
    }
}

fn on_event(nesso: &mut Nesso, id: &str, event: Event<Waiting, Agreed>, tx: &mut Tx) {
    let mut requests = nesso.folders.requests.iter_mut();
    let Some((_, phase)) = requests.find(|(plugin, _)| plugin.id == id) else {
        return;
    };
    for effect in step(phase, event) {
        match effect {
            Effect::Save(agreed) => {
                let value = json!({ id: agreed.as_ref().map(Agreed::json) });
                let id = id.to_owned();
                settings::choose_and(nesso, "plugins", value, move |nesso, saved, tx| {
                    on_event(nesso, &id, Event::Saved(agreed, saved.is_ok()), tx);
                });
            }
            // It can want more than what the person has just agreed to.
            Effect::Run(command, _) => run(nesso, command, Some(Access::Edit), tx),
            Effect::Refuse(command) => command.not_agreed(true),
            Effect::Late(command) => command.not_agreed(false),
            Effect::Unsaved(command) => command.unsaved(),
        }
    }
}

/// The first request without an answer.
pub fn request(nesso: &Nesso, theme: &'static Theme) -> Option<Toast> {
    let mut requests = nesso.folders.requests.iter();
    let (plugin, _) = requests.find(|(_, phase)| matches!(phase, Phase::Asked(_)))?;
    let Agreed {
        folder,
        read,
        write,
    } = &plugin.wants;
    let answers = [
        (t!("folder.refuse"), None),
        // What is on screen, whatever comes meanwhile.
        (t!("folder.load"), Some(plugin.wants.clone())),
    ];
    let answers = answers.map(|(label, agreed)| {
        let id = plugin.id.clone();
        answer(label, move |nesso, tx| {
            on_event(nesso, &id, Event::Answer(agreed.clone()), tx);
        })
    });
    let key = format!("folder-{}", plugin.id);
    let title = t!("folder.title", name = plugin.label(language::current()));
    let (folder, read, write) = (in_home(folder), in_words(read), in_words(write));
    let text = t!("folder.text", folder = folder, read = read, write = write);
    let toast = toast(theme, &key, Tone::Question, &title, Some(&text), answers);
    let glyph = rune::icon(icon(plugin.icon), 16.0);
    Some(toast.lead(glyph.color(theme.c.icon_base)))
}

fn in_words(types: &Types) -> String {
    let Types::These(names) = types else {
        return t!("folder.everything").into();
    };
    if names.is_empty() {
        return t!("folder.own").into();
    }
    let names = names.iter().map(|name| match &**name {
        "concept" => t!("folder.concepts"),
        "group" => t!("folder.groups"),
        "membership" => t!("folder.memberships"),
        "project" => t!("folder.projects"),
        "relation" => t!("folder.relations"),
        "relation-type" => t!("folder.relation-types"),
        other => other,
    });
    names.collect::<Vec<_>>().join(", ")
}
