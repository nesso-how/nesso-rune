//! Who uses Nesso from outside its window, and what the person lets them do.

use crate::{Caller, Error, ErrorCode, plugins::is_plain};
use nesso_core::{Author, ErrorCode as Core, Permissions};
use serde_json::{Value as Json, json};
use std::{fs, io, path::Path};

/// The name of whoever doesn't say one.
pub const NAMELESS: &str = "Terminal";

const FILE: &str = "settings.json";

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

/// What the person lets an agent do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Everything, but nothing to change.
    Read,
    /// It can also read.
    Edit,
}

pub fn caller(name: &str, access: Access) -> Caller {
    Caller {
        author: Author::Agent(name.into()),
        permissions: match access {
            Access::Read => Permissions::Read,
            Access::Edit => Permissions::All,
        },
        visit: None,
    }
}

/// With the window closed, which could ask for it.
pub fn no_permission(name: &str) -> Error {
    let message = format!(
        "{name} has no permission yet; ask the person to open Nesso, then try again, and Nesso \
         asks them for it"
    );
    Error::new(ErrorCode::Core(Core::PermissionDenied), message)
}

/// For a change, once the person has chosen that it only reads.
pub fn read_only(name: &str) -> Error {
    let message = format!(
        "The person lets {name} only read, so nothing has changed; don't try again unless they tell \
         you that it can edit"
    );
    Error::new(ErrorCode::Core(Core::PermissionDenied), message)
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

/// What the person lets this agent do now, if they have said it. It is read again each time, so a
/// change by them counts at once.
pub fn access(folder: &Path, name: &str) -> Result<Option<Access>, Error> {
    check_name(name)?;
    let settings = settings(folder)?;
    match settings["agents"].get(name).map(Json::as_str) {
        None => Ok(None),
        Some(Some("read")) => Ok(Some(Access::Read)),
        Some(Some("edit")) => Ok(Some(Access::Edit)),
        Some(_) => Err(unreadable(&format!(
            r#"agents.{name} must be "read" or "edit""#
        ))),
    }
}

/// The person lets this agent do so much, from now on. Only for who has the document open, and one
/// at a time: two together would lose a permission.
pub fn allow(folder: &Path, name: &str, access: Access) -> Result<(), Error> {
    let mut settings = settings(folder)?;
    settings["agents"][name] = json!(match access {
        Access::Read => "read",
        Access::Edit => "edit",
    });
    // Under another name first, so stopping halfway leaves the last ones whole.
    let part = folder.join("settings.json.part");
    fs::write(&part, format!("{settings:#}\n"))?;
    Ok(fs::rename(part, folder.join(FILE))?)
}

/// An object, whose `agents` is one too if it is there.
fn settings(folder: &Path) -> Result<Json, Error> {
    let text = match fs::read(folder.join(FILE)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(json!({})),
        text => text?,
    };
    let settings: Json =
        serde_json::from_slice(&text).map_err(|error| unreadable(&error.to_string()))?;
    if !settings.is_object() {
        return Err(unreadable("they must be an object"));
    }
    if settings.get("agents").is_some_and(|it| !it.is_object()) {
        return Err(unreadable("agents must be an object"));
    }
    Ok(settings)
}

fn unreadable(reason: &str) -> Error {
    Error::because(ErrorCode::InvalidSettings, reason, |reason| {
        format!("Nesso's settings can't be read ({reason}); ask the person to correct them")
    })
}

#[cfg(test)]
mod tests;
