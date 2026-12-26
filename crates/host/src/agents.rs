//! Who uses Nesso from outside its window, and what the person lets them do.

use crate::{Caller, Error, ErrorCode, plugins::is_plain, settings};
use nesso_core::{Author, ErrorCode as Core, Permissions};
use serde_json::{Value as Json, json};
use std::{collections::BTreeMap, path::Path};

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

/// For a change by who can only read, until the open window asks the person about it.
pub fn read_only(name: &str) -> Error {
    let message = format!(
        "The person lets {name} only read, so nothing has changed; don't try again unless they tell \
         you to: Nesso, if it is open, then asks them whether {name} can edit too"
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
    let settings = settings::read(folder)?;
    match settings["agents"].get(name).map(given) {
        None => Ok(None),
        Some(Some(access)) => Ok(Some(access)),
        Some(None) => Err(settings::unreadable(&format!(
            r#"agents.{name} must be "read" or "edit""#
        ))),
    }
}

fn given(value: &Json) -> Option<Access> {
    match value.as_str() {
        Some("read") => Some(Access::Read),
        Some("edit") => Some(Access::Edit),
        _ => None,
    }
}

/// Those with a permission, or with something else in its place, which lets them do nothing.
pub fn agents(folder: &Path) -> Result<BTreeMap<String, Option<Access>>, Error> {
    let settings = settings::read(folder)?;
    let agents = settings["agents"].as_object().into_iter().flatten();
    Ok(agents
        .map(|(name, value)| (name.clone(), given(value)))
        .collect())
}

/// The person lets this agent do so much, from now on, or None to be asked again. Only for who has
/// the document open.
pub fn allow(folder: &Path, name: &str, access: Option<Access>) -> Result<(), Error> {
    let access = access.map(|access| match access {
        Access::Read => "read",
        Access::Edit => "edit",
    });
    settings::change(folder, |settings| {
        settings::set(settings, "agents", json!({ name: access }));
        Ok(())
    })
}

#[cfg(test)]
mod tests;
