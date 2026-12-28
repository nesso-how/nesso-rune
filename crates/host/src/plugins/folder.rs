//! A plugin in a folder of this computer: what is read of it, and what the person agreed that it
//! can do.

use super::Manifest;
use crate::{Error, ErrorCode, Sources, display_path};
use nesso_core::{Name, Permissions, Types};
use serde_json::{Value as Json, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// More than any plugin has, in files and in bytes: past them it is another folder, such as the home
/// of the person.
const MOST_FILES: usize = 2_000;
const MOST_BYTES: u64 = 16 << 20;

/// What a plugin in a folder can do, beside what is its own. `read` has all that `write` has.
#[derive(Clone, Debug, PartialEq)]
pub struct Agreed {
    /// The real one, without links.
    pub folder: PathBuf,
    pub read: Types,
    pub write: Types,
}

/// A plugin as its folder has it now, which the person may have to agree to.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    /// One of [`ICONS`](super::ICONS).
    pub icon: Option<&'static str>,
    pub wants: Agreed,
    pub files: Sources,
}

impl Agreed {
    /// All that this manifest asks for.
    pub(super) fn wanted(folder: &Path, manifest: &Manifest) -> Self {
        let others = |types: &Types| match types {
            Types::All => Types::All,
            Types::These(names) => {
                let others = names.iter();
                let others = others.filter(|name| !manifest.types.contains_key(*name));
                Types::These(others.cloned().collect())
            }
        };
        let (read, write) = match &manifest.permissions {
            Permissions::Only { read, write } => (others(read), others(write)),
            _ => (Types::All, Types::All),
        };
        let read = match (read, &write) {
            (Types::These(read), Types::These(write)) => Types::These(&read | write),
            _ => Types::All,
        };
        let folder = folder.into();
        Self {
            folder,
            read,
            write,
        }
    }

    /// Whether who agreed to the other has agreed to this too.
    pub fn is_within(&self, other: &Self) -> bool {
        let covers = |all: &Types, some: &Types| match (all, some) {
            (Types::All, _) => true,
            (_, Types::All) => false,
            (Types::These(all), Types::These(some)) => some.is_subset(all),
        };
        self.folder == other.folder
            && covers(&other.read, &self.read)
            && covers(&other.write, &self.write)
    }

    /// The manifest of the plugin with this id, if these files want no more than this.
    pub(crate) fn check(
        &self,
        id: &str,
        files: &Sources,
        language: &str,
    ) -> Result<Manifest, Error> {
        let manifest = Manifest::of(files, language)?;
        if *manifest.id != *id {
            let folder = display_path(&self.folder);
            return Err(refuse(format!(
                "The folder {folder} now has the plugin {}, and not {id}",
                manifest.id
            )));
        }
        if !Self::wanted(&self.folder, &manifest).is_within(self) {
            let folder = display_path(&self.folder);
            // CLI errors are JSON: keep the Windows command free of JSON escapes.
            let ask = if cfg!(windows) {
                format!("ask again from {folder} with nesso plugin dev .")
            } else {
                format!("ask them with nesso plugin dev {folder:?}")
            };
            let problem =
                format!("The plugin {id} now wants to do more than the person agreed to; {ask}");
            return Err(Error::because(ErrorCode::PluginWantsMore, id, |_| problem));
        }
        Ok(manifest)
    }

    /// As in the settings.
    pub fn json(&self) -> Json {
        let types = |types: &Types| match types {
            Types::All => json!("all"),
            Types::These(names) => names.iter().map(|name| json!(**name)).collect(),
        };
        json!({
            "folder": self.folder,
            "read": types(&self.read),
            "write": types(&self.write),
        })
    }

    pub(crate) fn from_json(json: &Json) -> Option<Self> {
        let types = |name| match json.get(name)? {
            Json::String(all) if all == "all" => Some(Types::All),
            Json::Array(names) => {
                let names = names.iter().map(|name| Some(Name::from(name.as_str()?)));
                Some(Types::These(names.collect::<Option<_>>()?))
            }
            _ => None,
        };
        let folder = Path::new(json.get("folder")?.as_str()?);
        folder.is_absolute().then_some(())?;
        Some(Self {
            folder: folder.into(),
            read: types("read")?,
            write: types("write")?,
        })
    }

    /// The files now in the folder, if it still is the one the person agreed to.
    pub fn read(&self) -> Result<Sources, Error> {
        match fs::canonicalize(&self.folder) {
            Ok(folder) if folder == self.folder => read(&folder),
            _ => {
                let write = |_: &str| {
                    let folder = display_path(&self.folder);
                    format!("The folder {folder} isn't there any more, or leads to another")
                };
                let folder = self.folder.display();
                Err(Error::because(ErrorCode::NoPluginFolder, folder, write))
            }
        }
    }
}

impl Candidate {
    /// For the person.
    pub fn label(&self, language: &str) -> String {
        Manifest::of(&self.files, language).map_or_else(|_| self.id.clone(), |it| it.label)
    }

    /// `others` are those with an id that nobody else can have.
    pub(crate) fn read(
        folder: &Path,
        others: impl IntoIterator<Item = Sources>,
    ) -> Result<Self, Error> {
        // Whoever asks can pass a link, which could then lead elsewhere.
        let real = fs::canonicalize(folder);
        let folder = &real
            .map_err(|error| refuse(format!("Can't use {}: {error}", display_path(folder))))?;
        let files = read(folder)?;
        let manifest = Manifest::of(&files, "en")?;
        let id = &manifest.id;
        if manifest.theme.is_some() {
            return Err(refuse(format!(
                "{id} is a theme, which is only data, and for now the window has only the themes \
                 that come with Nesso; check it with nesso plugin test"
            )));
        }
        if others.into_iter().any(|files| has_id(&files, id)) {
            return Err(refuse(format!(
                "Nesso already has a plugin called {id}; change nesso.id in package.json"
            )));
        }
        // It would make the question to the person say something else, or be too long to read.
        let path = folder.to_str().filter(|path| is_line(path, 240, &[]));
        path.ok_or_else(|| {
            refuse(
                "The path of the folder is too long to show to the person, or has characters that \
                 can't be seen; move the folder"
                    .into(),
            )
        })?;
        Ok(Self {
            id: id.to_string(),
            icon: manifest.icon,
            wants: Agreed::wanted(folder, &manifest),
            files,
        })
    }
}

pub(crate) fn has_id(files: &Sources, id: &str) -> bool {
    Manifest::of(files, "en").is_ok_and(|manifest| *manifest.id == *id)
}

/// Unseen too, but some scripts and emoji need them.
pub(super) const JOINERS: &[char] = &['\u{200c}', '\u{200d}', '\u{fe0f}'];

/// Whether a person reads this text as it is written: on one line, with none of the characters known
/// to be unseen or to turn the text around, except for `allowed`.
pub(crate) fn is_line(text: &str, most: usize, allowed: &[char]) -> bool {
    let is_hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}'
                | '\u{17b5}' | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}')
    };
    text.contains(|c: char| !c.is_whitespace() && !is_hidden(c))
        && text.chars().count() <= most
        && !text.contains(|c| is_hidden(c) && !allowed.contains(&c))
}

fn refuse(problem: String) -> Error {
    Error::new(ErrorCode::InvalidPlugin, problem)
}

/// The files of the plugin in this folder: those that `Sources::from_dir` reads, which never ends if
/// two links go round, and leaves nothing out.
pub(crate) fn read(folder: &Path) -> Result<Sources, Error> {
    if !folder.join("package.json").is_file() {
        return Err(refuse(format!(
            "{} has no package.json, so it isn't a plugin; make one with nesso plugin new FOLDER",
            display_path(folder)
        )));
    }
    let mut found = Found::default();
    found.walk(folder, "")?;
    Ok(found.files)
}

#[derive(Default)]
struct Found {
    files: Sources,
    /// The folders being read, each in the one before.
    within: Vec<PathBuf>,
    count: usize,
    bytes: u64,
}

impl Found {
    fn walk(&mut self, folder: &Path, prefix: &str) -> Result<(), Error> {
        let failed = |path: &Path, error: io::Error| {
            refuse(format!("Can't read {}: {error}", display_path(path)))
        };
        let real = fs::canonicalize(folder).map_err(|error| failed(folder, error))?;
        if self.within.contains(&real) {
            return Err(refuse(format!(
                "{} is a link to a folder that it is in, so reading it would never end; remove the \
                 link",
                display_path(folder)
            )));
        }
        self.within.push(real);
        for entry in fs::read_dir(folder).map_err(|error| failed(folder, error))? {
            let path = entry.map_err(|error| failed(folder, error))?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            // Such as `.git`.
            if name.starts_with('.') {
                continue;
            }
            // Follows links. One that leads nowhere is of no file.
            let Ok(about) = fs::metadata(&path) else {
                continue;
            };
            let ends = |end| name.ends_with(end);
            let is_ours = [".js", ".jsx", ".ts", ".tsx", ".json"]
                .into_iter()
                .any(ends);
            let is_ours = about.is_file() && is_ours && !ends(".d.ts");
            self.count += 1;
            self.bytes += if is_ours { about.len() } else { 0 };
            if self.count > MOST_FILES || self.bytes > MOST_BYTES {
                return Err(refuse(format!(
                    "There are more than {MOST_FILES} files or {} MB, at {}; pass the folder of the \
                     plugin alone, without packages installed in it",
                    MOST_BYTES >> 20,
                    display_path(folder)
                )));
            }
            let name = format!("{prefix}{name}");
            if about.is_dir() {
                self.walk(&path, &format!("{name}/"))?;
            } else if is_ours {
                let text = fs::read_to_string(&path).map_err(|error| failed(&path, error))?;
                self.files.insert(name, text);
            }
        }
        self.within.pop();
        Ok(())
    }
}
