//! The shared folder on disk: a folder for each computer, with its numbered files.

use super::file::{self, Head, Unreadable};
use crate::{Error, storage::backup::sync};
use nesso_core::Computer;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    fs::{self, DirEntry, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Far more than a real one, which has about 20 MB with 68,000 records.
const LARGEST: u64 = 256 << 20;

pub struct Entry {
    pub full: bool,
    pub path: PathBuf,
}

/// By number.
pub type Files = BTreeMap<i64, Entry>;
/// The size and the date, to know when a file changes. `None` if it isn't there.
pub type Stamp = Option<(u64, SystemTime)>;

/// The document in a folder.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub id: String,
    /// The computers that have it.
    pub names: Vec<String>,
    pub is_empty: bool,
}

/// Looks at what is there. If nothing of the others can be read it says why: the folder isn't empty.
/// This computer counts with its document, also if its files can't be read now.
pub fn look(folder: &Path, own: &Computer, document: &str) -> Result<Option<Found>, Error> {
    let mut names: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut with_records, mut unread) = (BTreeSet::new(), None);
    for (computer, files) in list(folder)? {
        if computer == *own {
            if !files.is_empty() {
                names
                    .entry(document.into())
                    .or_default()
                    .push(String::new());
            }
            continue;
        }
        let read = || {
            let full = files.values().rfind(|it| it.full);
            let text = open(&full.ok_or(Unreadable::Partial)?.path)?;
            let (head, groups) = file::read_head(&text)?;
            let groups = file::read_groups(groups).map_err(Unreadable::Damaged)?;
            Ok((head, !groups.is_empty() || files.len() > 1))
        };
        match read() {
            Ok((Head { document, name, .. }, has_records)) => {
                if has_records {
                    with_records.insert(document.clone());
                }
                names.entry(document).or_default().push(name);
            }
            Err(error) => unread = Some(error),
        }
    }
    let votes = names.iter().map(|(id, names)| (id.clone(), names.len()));
    match (elected(votes), unread) {
        (Some(id), _) => Ok(Some(Found {
            is_empty: !with_records.contains(&id),
            names: names.remove(&id).unwrap_or_default(),
            id,
        })),
        (None, None) => Ok(None),
        (None, Some(error)) => Err(super::not_ready(error)),
    }
}

/// Two computers can both start in a folder that seemed empty to them. It is of the document that
/// most of them have, or of the one with the lowest id, so only one of the two has to ask.
pub fn elected(votes: impl IntoIterator<Item = (String, usize)>) -> Option<String> {
    let votes = votes.into_iter().map(|(id, count)| (count, Reverse(id)));
    votes.max().map(|(_, Reverse(id))| id)
}

/// The files of each computer. Only exact names count: a service gives others to its copies.
/// Anything else, such as a link or a pipe, wasn't written by Nesso, and could block.
pub fn list(folder: &Path) -> io::Result<BTreeMap<Computer, Files>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| is_computer(name)) else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let mut files = Files::new();
        for entry in fs::read_dir(entry.path())? {
            let entry = entry?;
            let known = entry.file_name().to_str().and_then(parse);
            if let Some((number, full)) = known.filter(|_| is_file(&entry)) {
                let path = entry.path();
                files.insert(number, Entry { full, path });
            }
        }
        all.insert(name.into(), files);
    }
    Ok(all)
}

/// An iCloud placeholder for a file we haven't read must survive removal.
pub(super) fn check_placeholders(folder: &Path, last: i64) -> Result<(), Error> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let pending = name
            .to_str()
            .and_then(|it| it.strip_prefix('.')?.strip_suffix(".icloud"))
            .and_then(parse);
        if pending.is_some_and(|(number, _)| number > last) && entry.file_type()?.is_file() {
            return Err(super::not_ready(Unreadable::Partial));
        }
    }
    Ok(())
}

fn is_file(entry: &DirEntry) -> bool {
    entry.file_type().is_ok_and(|it| it.is_file())
}

fn is_computer(name: &str) -> bool {
    let is_hex = |it: u8| it.is_ascii_digit() || (b'a'..=b'f').contains(&it);
    name.len() == 12 && name.bytes().all(is_hex)
}

fn name(number: i64, full: bool) -> String {
    format!("{number}{}.json", if full { ".full" } else { "" })
}

fn parse(text: &str) -> Option<(i64, bool)> {
    let stem = text.strip_suffix(".json")?;
    let digits = stem.strip_suffix(".full");
    let number = digits.unwrap_or(stem).parse().ok();
    // There is always a next one.
    let number = number.filter(|it| (1..i64::MAX).contains(it))?;
    let full = digits.is_some();
    (name(number, full) == text).then_some((number, full))
}

pub fn stamp(path: &Path) -> Stamp {
    let known = fs::symlink_metadata(path).ok()?;
    Some((known.len(), known.modified().ok()?))
}

/// The content of a file of another computer.
pub fn open(path: &Path) -> Result<String, Unreadable> {
    let damaged = |reason: &str| Unreadable::Damaged(reason.into());
    if stamp(path).ok_or(Unreadable::Partial)?.0 > LARGEST {
        return Err(damaged("it is too large"));
    }
    let bytes = fs::read(path).map_err(|_| Unreadable::Partial)?;
    String::from_utf8(bytes).map_err(|_| damaged("it isn't text"))
}

/// Writes a file that is there only once it is whole and on disk. Services leave alone the names of
/// this kind of temporary ones.
pub fn write(folder: &Path, number: i64, full: bool, text: &str) -> io::Result<()> {
    match fs::create_dir(folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        // A link that someone else left there would lead out of the shared folder.
        Err(_) if !fs::symlink_metadata(folder)?.is_dir() => {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        _ => {}
    }
    let part = folder.join(format!("~{number}.tmp"));
    // Nor through one with this name.
    match fs::remove_file(&part) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = File::create_new(&part)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(part, folder.join(name(number, full)))?;
    sync(folder)
}
