//! The scenes of a plugin that is being written, for `nesso plugin test`.

use super::{Plugin, Plugins, function};
use crate::{Caller, Error, ErrorCode, storage::Storage};
use nesso_core::{Author, Permissions};
use rune_psychoscript::Sources;
use serde_json::{Value as Json, json};

/// The folder of the scenes of a plugin.
pub(crate) const SCENES: &str = "scenes";

/// A scene of a plugin that is being written, started with [`Plugins::scene`].
pub struct Scene(Plugin);

impl Plugins {
    /// Starts a scene of the plugin with these files. Its functions can change everything, as if
    /// they were commands, in a document that is there only for them.
    pub fn scene(&self, files: &Sources, name: &str) -> Result<Scene, Error> {
        let path = format!("./{SCENES}/{name}");
        let start = format!(
            "const scene = require({path:?});
             if (![\"undefined\", \"function\"].includes(typeof scene.check)) {{
               throw new TypeError(\"check is a function\");
             }}
             exports.commands = scene;"
        );
        let caller = Caller {
            author: Author::Person,
            permissions: Permissions::All,
            visit: None,
        };
        let files = files.clone().with("init.js", start);
        // Nobody waits for it at the window.
        let mut scene = self.start(&name.into(), files, caller, None, self.file_limits);
        let refuse = |problem: String| Error::new(ErrorCode::PluginFailed, problem);
        let exported = scene.exported().map_err(refuse)?;
        let known = ["prepare", "check"];
        if let Some(other) = exported
            .iter()
            .filter_map(|name| name.strip_prefix("commands."))
            .find(|name| !known.contains(name))
        {
            let problem = format!(
                "it exports {other}, but a scene has only prepare and check; put what scenes \
                 share in a file outside {SCENES}/"
            );
            return Err(refuse(problem));
        }
        if !exported.contains("commands.prepare") {
            let problem = "export a function called prepare, which creates the records and returns \
                           { project }";
            return Err(refuse(problem.into()));
        }
        let own = known
            .into_iter()
            .filter(|name| exported.contains(&format!("commands.{name}")));
        scene.commands = own.map(function).collect();
        Ok(Scene(scene))
    }

    /// The answer of one of the functions of a scene, or nothing if it doesn't have it.
    pub fn run_scene(
        &self,
        Scene(scene): &Scene,
        name: &str,
        storage: &mut Storage,
    ) -> Result<Json, Error> {
        if scene.commands.iter().all(|function| function.id != name) {
            return Ok(Json::Null);
        }
        let commands = vec![(name.into(), json!({}))];
        self.run_in(scene, commands, &Author::Person, storage)
    }

    /// Why this plugin couldn't be enabled, if it couldn't.
    pub fn refusal(&self, id: &str) -> Option<&Error> {
        self.refused.get(id)
    }

    /// Why a view or a section of this plugin has stopped, if one has.
    pub fn problem(&self, plugin: &str) -> Option<String> {
        let problems = self.enabled[plugin].problems.borrow();
        let (id, problem) = problems.first_key_value()?;
        Some(format!("{id}: {problem}"))
    }
}
