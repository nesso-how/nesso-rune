//! Who uses Nesso from outside its window, and what the person lets them do.

use crate::{Caller, Error, ErrorCode, plugins::is_plain};
use nesso_core::{Author, ErrorCode as Core, Permissions};
use serde_json::Value as Json;
use std::{fs, io, path::Path};

/// The name of whoever doesn't say one.
pub const NAMELESS: &str = "Terminal";

/// The most characters a name can have.
const LONGEST: usize = 30;

/// Names that could be taken for the person, for [`NAMELESS`], or for Nesso, in the languages of the
/// interface. Those of plugins depend on which there are.
const TAKEN: [&str; 7] = [
    "nesso",
    "person",
    "persona",
    "terminal",
    "terminale",
    "tu",
    "you",
];

/// The agent with this name, with the permission it has now: it is read again each time, so a change
/// by the person counts at once.
pub fn caller(folder: &Path, name: &str) -> Result<Caller, Error> {
    check_name(name)?;
    let permissions = permissions(folder, name)?.ok_or_else(|| {
        let message = format!(
            "{name} has no permission yet; ask the person to open Nesso, then try again, and Nesso \
             asks them for it"
        );
        Error::new(ErrorCode::Core(Core::PermissionDenied), message)
    })?;
    Ok(Caller {
        author: Author::Agent(name.into()),
        permissions,
        visit: None,
    })
}

/// Lowercase only, so no two names differ by their case alone.
fn check_name(name: &str) -> Result<(), Error> {
    let first = name.starts_with(|c: char| c.is_ascii_lowercase());
    let valid = first && is_plain(name) && name.len() <= LONGEST;
    if name == NAMELESS || valid && !TAKEN.contains(&name) {
        return Ok(());
    }
    let problem = if valid {
        "can't be the name of an agent, because it could be taken for someone else; choose another"
            .into()
    } else {
        format!(
            "isn't the name of an agent: use at most {LONGEST} lowercase letters, digits, and \
             hyphens, starting with a letter"
        )
    };
    let message = format!("{name:?} {problem}");
    Err(Error::new(ErrorCode::InvalidParameter, message))
}

/// What `settings.json` says of this agent, if anything.
fn permissions(folder: &Path, name: &str) -> Result<Option<Permissions>, Error> {
    let text = match fs::read(folder.join("settings.json")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        text => text?,
    };
    let unreadable = |reason: String| {
        Error::because(ErrorCode::InvalidSettings, reason, |reason| {
            format!("Nesso's settings can't be read ({reason}); ask the person to correct them")
        })
    };
    let settings: Json =
        serde_json::from_slice(&text).map_err(|error| unreadable(error.to_string()))?;
    let settings = settings.as_object();
    let settings = settings.ok_or_else(|| unreadable("they must be an object".into()))?;
    let Some(agents) = settings.get("agents") else {
        return Ok(None);
    };
    let agents = agents.as_object();
    let agents = agents.ok_or_else(|| unreadable("agents must be an object".into()))?;
    match agents.get(name).map(Json::as_str) {
        None => Ok(None),
        Some(Some("read")) => Ok(Some(Permissions::Read)),
        Some(Some("edit")) => Ok(Some(Permissions::All)),
        Some(_) => Err(unreadable(format!(
            r#"agents.{name} must be "read" or "edit""#
        ))),
    }
}

#[cfg(test)]
mod tests;
