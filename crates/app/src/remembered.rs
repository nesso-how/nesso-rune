//! What the window remembers from one launch to the next, in `window.json`. It is never worth an
//! error: whatever can't be read keeps its default.

use crate::{
    filter::{Filter, read_id},
    news::{News, VERSION},
    window::Nesso,
    zoom::Zoom,
};
use rune::{Tx, WindowPlacement};
use serde_json::{Value as Json, json};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write},
    path::Path,
};

const FILE: &str = "window.json";

pub fn read(folder: &Path) -> Json {
    let text = fs::read(folder.join(FILE)).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

/// Whoever has the document open writes it, so two windows never do it at once.
pub fn write(folder: &Path, window: &Json) -> io::Result<()> {
    write_whole(&folder.join(FILE), format!("{window:#}\n"))
}

/// Under another name first, so stopping halfway leaves the last one whole. The name is one that
/// nothing in the folder has, which can be any folder of the person. A link stays, and what it
/// points to is written. The permissions stay too, set before the text, so what is private is never
/// readable by others.
pub fn write_whole(file: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let file = match fs::canonicalize(file) {
        Err(error) if error.kind() == ErrorKind::NotFound && !file.is_symlink() => file.to_owned(),
        found => found?,
    };
    let old = file.exists().then(|| fs::metadata(&file)).transpose()?;
    let mut names = (0..).map(|n| file.with_file_name(format!("nesso-{n}.part")));
    let (part, mut new) = loop {
        let part = names.next().expect("there is no last number");
        match File::create_new(&part) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            new => break (part, new?),
        }
    };
    let allowed = old.map_or(Ok(()), |old| new.set_permissions(old.permissions()));
    let written = allowed.and_then(|()| new.write_all(contents.as_ref()));
    let written = written.and_then(|()| fs::rename(&part, file));
    written.inspect_err(|_| drop(fs::remove_file(&part)))
}

pub fn collect(nesso: &Nesso) -> Json {
    let place = nesso.place.map(|place| {
        json!({
            "position": place.position,
            "size": place.content_size,
            "scale": place.scale,
        })
    });
    let closed: Vec<_> = nesso.graph.closed.iter().map(Option::as_deref).collect();
    json!({
        "version": VERSION,
        "project": nesso.explorer.open,
        "filter": nesso.graph.filter.to_json(),
        "closed-groups": closed,
        "explorer-closed": nesso.explorer.closed().collect::<Vec<_>>(),
        "explorer": nesso.sidebar.width(),
        "details": nesso.details.pane.width(),
        "explorer-open": nesso.sidebar.is_open(),
        "details-open": nesso.details.pane.is_open(),
        "window": place,
        "zoom": nesso.zoom.steps(),
    })
}

/// Before the document opens, which then closes the project if it isn't there any more.
pub fn apply(nesso: &mut Nesso, window: &Json) {
    nesso.news = News::since(window);
    nesso.explorer.open = window["project"].as_str().map(str::to_owned);
    let closed = window["explorer-closed"].as_array().into_iter().flatten();
    let closed = closed.filter_map(|id| id.as_str().map(str::to_owned));
    nesso.explorer.remembered = closed.collect();
    // What isn't there any more leaves these too.
    nesso.graph.show_only(Filter::from_json(&window["filter"]));
    let closed = window["closed-groups"].as_array().into_iter().flatten();
    nesso.graph.closed = closed.filter_map(read_id).collect();
    nesso.place = place(window);
    nesso.zoom = Zoom::new(window["zoom"].as_i64().unwrap_or_default());
    let panes = [
        (&mut nesso.sidebar, "explorer", "explorer-open"),
        (&mut nesso.details.pane, "details", "details-open"),
    ];
    for (pane, width, open) in panes {
        if let Some(width) = window[width].as_f64() {
            pane.set_width(width as f32);
        }
        if let Some(open) = window[open].as_bool() {
            pane.set_open(open);
        }
    }
}

/// In pixels, as Rune reports it. Rune drops the position if no screen shows it any more.
pub fn place(window: &Json) -> Option<WindowPlacement> {
    let window = &window["window"];
    let pair = |name: &str| Some((window[name][0].as_i64()?, window[name][1].as_i64()?));
    let ((x, y), (width, height)) = (pair("position")?, pair("size")?);
    Some(WindowPlacement {
        position: (x.try_into().ok()?, y.try_into().ok()?),
        content_size: (width.try_into().ok()?, height.try_into().ok()?),
        scale: window["scale"].as_f64()?,
        ..Default::default()
    })
}

pub fn on_placement(nesso: &mut Nesso, place: WindowPlacement, _: &mut Tx) -> bool {
    // Full screen is as big as the screen, which isn't the size to go back to.
    if !place.full_screen && !place.minimized {
        nesso.place = Some(place);
    }
    false
}
