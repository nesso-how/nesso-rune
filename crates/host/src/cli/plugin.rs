//! `nesso plugin`: for who writes one. Nothing here opens the document, nor knows where it is.

use super::{Answer, help, params, refuse};
use crate::{
    Error, Sources, display_path,
    plugins::{Manifest, SCENES, function, has_id, read_folder},
};
use serde_json::{Value as Json, json};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf, absolute},
};

/// A plugin to try, in a document of its own.
pub struct Trial {
    pub id: String,
    pub files: Sources,
    /// The plugins that come with the program, without the one with the same id.
    pub others: Vec<Sources>,
    /// The folder where to save what each scene shows.
    pub images: Option<PathBuf>,
}

/// How a scene went.
#[derive(Default)]
pub struct Tried {
    pub images: Vec<PathBuf>,
    pub problem: Option<String>,
}

/// Runs the scene with this name. Fails if the plugin can't be enabled, and so has no scenes to try.
pub type TryScene = fn(&Trial, &str) -> Result<Tried, Error>;

/// What `new` writes, with the id of the plugin in place of `my-plugin`.
const TEMPLATE: [(&str, &str); 4] = [
    ("package.json", include_str!("template/package.json")),
    ("init.tsx", include_str!("template/init.tsx")),
    ("scenes/start.ts", include_str!("template/scenes/start.ts")),
    ("AGENTS.md", include_str!("template/AGENTS.md")),
];

pub fn answer(
    words: &[String],
    bundled: impl IntoIterator<Item = Sources>,
    themes: impl IntoIterator<Item = Sources>,
    try_scene: TryScene,
) -> Result<Answer, Error> {
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    match words[..] {
        [] => help(&["plugin".into()], bundled, &BTreeSet::new()).map(Ok),
        ["spec"] => Ok(Ok(include_str!("../../../../docs/plugins.md")
            .trim_end()
            .into())),
        ["new", folder] if !folder.starts_with('-') => {
            let folder = Path::new(folder);
            create(folder, bundled.into_iter().chain(themes))?;
            let command = test_command(folder);
            Ok(Ok(format!("Written. Try it with: {command}")))
        }
        ["test", folder, ..] if !folder.starts_with('-') => {
            test(folder.as_ref(), &words[2..], bundled, try_scene)
        }
        _ => Err(refuse(
            "plugin has spec, new FOLDER, test FOLDER, and dev FOLDER; see nesso help plugin",
        )),
    }
}

/// What to paste into the terminal after `plugin new`.
fn test_command(folder: &Path) -> String {
    let folder = display_path(folder);
    if !cfg!(windows) {
        return format!("nesso plugin test {folder:?}");
    }
    // PowerShell and cmd expand different characters even within double quotes.
    if folder.contains(['$', '`', '%', '!', '"', '“', '”', '„', '‟']) {
        return format!("nesso plugin test .\nRun it from this folder:\n{folder}");
    }
    // A final backslash would escape the closing quote in native argument parsing.
    let end = if folder.ends_with('\\') { "." } else { "" };
    format!("nesso plugin test \"{folder}{end}\"")
}

#[cfg(all(test, windows))]
#[test]
fn plugin_test_commands_can_be_pasted_into_windows_shells() {
    let command = |folder| test_command(Path::new(folder));
    assert_eq!(
        command(r"\\?\C:\My plugins\reading-list"),
        r#"nesso plugin test "C:\My plugins\reading-list""#
    );
    assert_eq!(
        command(r"C:\My plugins\reading-list\"),
        r#"nesso plugin test "C:\My plugins\reading-list\.""#
    );
    assert_eq!(
        command(r"C:\$notes\reading-list"),
        "nesso plugin test .\nRun it from this folder:\nC:\\$notes\\reading-list"
    );
}

/// Writes a plugin that works, with the name of the folder as its id.
fn create(folder: &Path, others: impl IntoIterator<Item = Sources>) -> Result<(), Error> {
    let at = display_path(folder);
    let full = absolute(folder).unwrap_or_default();
    let id = full.file_name().unwrap_or_default().to_string_lossy();
    let files = TEMPLATE.map(|(path, text)| (path, text.replace("my-plugin", &id)));
    let [(_, package), ..] = &files;
    let manifest = Manifest::of(&Sources::new().with("package.json", package.as_str()), "en");
    let taken = others.into_iter().any(|files| has_id(&files, &id));
    if manifest.is_err() || taken {
        let problem = match manifest {
            Err(error) => error.message,
            Ok(_) => format!("Nesso already has a plugin called {id}"),
        };
        return Err(refuse(&format!(
            "The name of the folder becomes the id of the plugin, and {id:?} can't be one; choose \
             another: {problem}"
        )));
    }
    let is_empty = match fs::read_dir(folder) {
        Ok(mut files) => files.next().is_none(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => true,
        Err(error) => return Err(refuse(&format!("Can't use {at}: {error}"))),
    };
    if !is_empty {
        let problem = format!("{at} isn't empty; pass a new folder");
        return Err(refuse(&problem));
    }
    let write = |(path, text): &(&str, String)| {
        let path = folder.join(path);
        path.parent().map_or(Ok(()), fs::create_dir_all)?;
        fs::write(path, text)
    };
    let written = files.iter().try_for_each(write);
    written.map_err(|error| refuse(&format!("Can't write in {at}: {error}")))
}

/// The full path of a folder, for a window that runs in another.
pub fn full_path(folder: &str) -> Result<String, Error> {
    let full = absolute(folder)
        .ok()
        .and_then(|full| full.into_os_string().into_string().ok());
    full.ok_or_else(|| {
        let folder = display_path(Path::new(folder));
        let folder = if cfg!(windows) {
            format!("\"{folder}\"")
        } else {
            format!("{folder:?}")
        };
        refuse(&format!("Can't tell the full path of {folder}; pass that"))
    })
}

/// Runs every scene of the plugin in this folder, or one, and gives how each went.
fn test(
    folder: &Path,
    flags: &[&str],
    bundled: impl IntoIterator<Item = Sources>,
    try_scene: TryScene,
) -> Result<Answer, Error> {
    let flags: Vec<_> = flags.iter().map(|&flag| flag.to_owned()).collect();
    let options = params(&function("plugin.test"), &flags)?;
    let options = options.as_object().into_iter().flatten();
    let (mut wanted, mut images) = (None, None);
    for (name, value) in options {
        let value = value.as_str().map(str::to_owned);
        match name.as_str() {
            "scene" => wanted = value,
            "images" => images = value.map(PathBuf::from),
            _ => {
                let problem = format!("plugin test has --scene and --images, not --{name}");
                return Err(refuse(&problem));
            }
        }
    }

    let at = display_path(folder);
    let files = read_folder(folder)?;
    let manifest = Manifest::of(&files, "en")?;
    if manifest.theme.is_some() {
        if images.is_some() || wanted.is_some() {
            return Err(refuse("A theme has no scenes; run it without options"));
        }
        // Reading it has checked it.
        return Ok(Ok("[]".into()));
    }
    let scenes = files.paths().filter_map(|path| {
        let file = path.strip_prefix(SCENES)?.strip_prefix('/')?;
        let (name, kind) = file.rsplit_once('.')?;
        (kind != "json" && !name.contains('/')).then(|| name.to_owned())
    });
    let mut scenes: Vec<_> = scenes.collect();
    if scenes.is_empty() {
        let problem = format!(
            "{at} has nothing to try; add {SCENES}/start.ts, as \"Scenes\" in nesso plugin spec says"
        );
        return Err(refuse(&problem));
    }
    scenes.sort();
    if let Some([name, _]) = scenes.array_windows().find(|[a, b]| a == b) {
        let problem = format!("Two scenes are called {name}; rename one of the files");
        return Err(refuse(&problem));
    }
    if let Some(wanted) = wanted {
        let known = scenes.join(", ");
        scenes.retain(|name| *name == wanted);
        if scenes.is_empty() {
            let problem = format!("There is no scene called {wanted}; there are: {known}");
            return Err(refuse(&problem));
        }
    }
    if let Some(images) = &images {
        let made = fs::create_dir_all(images);
        let problem = |error| refuse(&format!("Can't use {}: {error}", display_path(images)));
        made.map_err(problem)?;
    }
    let trial = Trial {
        others: bundled
            .into_iter()
            .filter(|files| !has_id(files, &manifest.id))
            .collect(),
        id: manifest.id.to_string(),
        files,
        images,
    };
    let mut lines = Vec::new();
    let mut failed = false;
    for scene in scenes {
        let tried = try_scene(&trial, &scene)?;
        let mut line = json!({ "scene": scene, "ok": tried.problem.is_none() });
        failed |= tried.problem.is_some();
        if let Some(problem) = tried.problem {
            line["error"] = problem.into();
        }
        if !tried.images.is_empty() {
            line["images"] = tried
                .images
                .iter()
                .map(|path| json!(path))
                .collect::<Json>();
        }
        lines.push(line.to_string());
    }
    // One on each line, easier to read than all on one.
    let answer = format!("[\n{}\n]", lines.join(",\n"));
    Ok(if failed { Err(answer) } else { Ok(answer) })
}
