# Architecture

What exists today that the code doesn't show: rules, contracts, and the reasons for choices that aren't obvious. How the interface behaves is in its code, tests, and scenes. What is still to build is in [PLAN.md](PLAN.md), and the plugin API in [docs/plugins.md](docs/plugins.md).

## Core

`crates/core` answers one question: what is valid? It receives operations and answers with the new data or an error. Something belongs here only if plugins that don't know each other must agree on what it means, or if a plugin's mistake could damage other plugins' data or security.

It never uses Rune, files, the network, the clock, or randomness: callers pass in times and ids. Two checks hold this:

- The crate is `no_std`, so the compiler refuses all of `std` that touches the outside. A list of forbidden functions in `clippy.toml` would always miss some. It also rules out `HashMap`, whose order is random: the core uses `BTreeMap`, which takes about 33 ms instead of 19 to open 30,000 records.
- `crates/core/deny.toml` allows no dependency at all, Rune included. `proptest` is used by tests only.

### Data

| Record type | Fields | Why in the core |
|---|---|---|
| `concept` | `name`, optional `note` in Markdown | The common language of plugins |
| `relation` | `source` and `target`, both concepts; optional `type` | Same |
| `relation-type` | `name` | Same |
| `project` | `name`, optional `note`, `group`, `pinned`, `order` | Map, review, and reading must know what you are working on |
| `membership` | `project`, `concept`: its key | Says which concepts are in a project |
| `group` | `name`, optional `order` | Organizes projects in the Explorer |
| of a plugin, such as `review.answer` | declared by the plugin | Gives plugins their own data with the same guarantees |

All but the last mean something to Nesso; the core keeps plugin records without knowing what they mean. Concepts and relations aren't a plugin because, without a shared meaning, Nesso would be a generic database and every plugin would invent its own concepts.

A `name` is required but can be empty, so a project can exist before it has one.

**Flat records.** Every record has the same shape: id, record type, version, and a few simple fields. A field is text, a finite number, yes/no, a date, or a reference to a record of a declared type. No lists or nested objects: a list becomes several records.

**Dates** are instants, in whole milliseconds since 1970 UTC, like JavaScript's `Date.now()`. An instant has one form only and compares without conversions, and the core has no text to parse.

**Ids** are lowercase UUIDs, passed in by the caller. A record type can instead have a **key**: the required references that identify a record, such as project and concept for a membership. Its id is the type followed by the ids they point to, `membership:<project>:<concept>`, so two devices that add the same concept to the same project offline end up with one membership. Because all other ids are UUIDs, nobody can take the id of a record with a key. Key fields never change: what can change has its own permanent id.

**References.** If the target of a required reference is deleted, so is the record; an optional reference is cleared. All in the same change, so one undo brings everything back:

| Action | Effect |
|---|---|
| Remove a concept from a project | its membership goes, and with it everything plugins attached to that membership, such as its place on the map; the concept stays in the graph |
| Delete a concept | its relations and all its memberships go too |
| Delete a project | its memberships go, and with them everything plugins attached to them; relations stay between the concepts that stay |
| Delete a group | its projects stay, without a group |

**Relations** have two rules of their own:

- No two are identical, with the same source, target, and type, or both without a type. So deleting a relation type is refused if it would leave two like that; the error names the relations to change.
- A concept has no relation to itself. The current Nesso's format allows it, but its interface doesn't, and a map wouldn't draw it. Allowing it later is easy, forbidding it later is not.

### Record types

- A plugin's declaration gives its record type a version, fields, and a key. Its name starts with the plugin's id.
- A document opens with the declarations saved beside its records, so no type is ever unknown, even when its plugin isn't installed: when a concept is deleted, only the declaration says whether a record pointing to it goes too.
- Every record carries the version of its type. The core refuses to open one with another version, so no format change goes unnoticed.
- A declaration can be replaced only while it has no records, so while writing a plugin its version doesn't have to change at every attempt. Undo and redo steps that would bring back records of the old one are dropped.
- Opening fails on the first record that isn't valid and says which, instead of dropping it.

### Operations

Data changes only through `Document::transaction`, which makes one undo step of one or more batches of `create`, `update`, and `delete`:

- A batch passes in full or not at all. References and the rules about relations are checked once it is complete, so its operations can create a record before the one it points to.
- Each batch sees those before it. If the caller gives up, for example because one was refused, the document goes back to how it was, redo included.
- Only the given fields change, so changes to different fields merge.
- Deleting a record that the same batch already took away is not an error: a concept and its relations can be deleted together, in any order.
- Each undo step has an author, person, plugin, or agent, and the name of its command. The host sets the author, so nobody can claim to be someone else.
- What changes nothing leaves no undo step, and any change drops redo.
- A change can carry a `Visit`, made anew each time a person enters a field that is saved as they write. It joins the last step if that is of the same visit, author, and command, so whatever comes in between, such as an agent's change, stays a step of its own. If the visit ends up changing nothing, its step goes.
- Changing, undoing, and redoing tell the ids of every record they touched, also through references: the host saves those. After a change that joins, they are those of that change only.
- For each record type, a count grows when a record is created or deleted, and one per field when that field changes, also through undo and redo. So a view knows when to redraw.

**Permissions** are the record types a caller can read and write, not single changes: whoever can rename a concept can also delete it. Writing includes reading, because the answer to a change already tells something about what is there, such as an identical relation. A batch needs them for the records its operations name; what a deletion takes with it through references is always allowed, whatever its type.

**Errors** have a stable code, in `ErrorCode`, and a message that says how to fix the problem: agents read them too. Invalid input never panics.

## Host

`crates/host` is a library for everything Nesso does without a window.

### Commands

Whoever changes a document does it with a command, apart from importing, through `Storage::run`, or `Storage::transaction` for several as one undo step. `commands()` lists them with their readable names and parameters.

- They are few and general: less code, and less for an agent to learn. The cost is that undo says "update project", not "rename project".
- The record's fields come from the core's declarations, so the two can't drift apart.
- The commands of a `Storage::transaction` all pass or none does, even if the caller ignores an error, and nothing goes to disk before the last one.
- A command never asks for confirmation; the interface does, before running it.
- **New ids** come from SQLite's random numbers, seeded by the system, which avoids a dependency. The caller can also choose the id, to know it beforehand.
- **Order:** a move normally changes one record, with a number between its neighbors. The others are numbered again only when none is left there.
- **`delete-orphans`**, which also deletes the concepts that are in no other project, is off unless given, so forgetting it loses nothing.
- **A relation's `type` is a name:** it reuses the type with that name, whatever the spaces around it and the case, or creates it. No command renames or deletes a type. Giving a name needs permission to read relation types, or the answer would tell which ones exist.
- **Names have a limit in the commands,** and not in the core: a longer one can come from an import, and a document that has it is valid. A command accepts it only if a record of that type already has it, so it can be saved as it is and copied, but any change must respect the limit. A plugin that creates a concept with `apply` runs no command, so nothing checks its name.
- **Undo and redo:** a person can do it to any change; an agent or a plugin only to its own, so it can't take back by mistake what a person has just done. Permissions wouldn't be enough: deleting a concept also takes records of plugins the agent can't write, and it couldn't undo that.

Errors are like the core's, with more codes, all in the host's `ErrorCode`. They are in English, because the host doesn't know the language of the window.

### Plugins

`Plugins` holds the plugins that are enabled, and [docs/plugins.md](docs/plugins.md) says what one can do. The reasons behind it:

- **It is apart from `Storage`** because a script stays on the thread that started it, while a document is opened and closed on another.
- **Scripts run on the window's thread,** because Rune builds the interface there and a view gives it elements directly. So a slow plugin delays the window, by 250 ms at most, except in the cases listed in the risks of `PLAN.md`.
- **What a view read is counted by record type and field,** not by record, which is simpler and never misses a change.
- **The commands of an event start once it is over,** because the script can't run one while it is running. Each still has only the permissions it would have on its own.
- **After a failure the script starts again,** because its variables can be wrong. If an event fails nothing else stops, because a script doesn't say which of its views the event came from.
- The storage lends the document to the script only for a call. If something held it longer, the next change would have to copy it all; it panics instead, so that a test finds it.
- The sandbox, `rune-psychoscript`, brings about 130 other crates, most of Rune, though the host opens no window.

### Importing from the previous Nesso

"Previous" is the Nesso before Rune, which `PLAN.md` calls current. The host reads one of its backup files, the only ones that hold every map with its groups, and never touches its data. `import::read` says what would come in, away from the UI thread and before anything changes; `Storage::import` adds it all as one undo step, or nothing.

| Previous Nesso | Here |
|---|---|
| map, with name, notes, and pin | project |
| map group | group |
| concept and its notes | concept, shared between projects as it was between maps; one on no map stays in the graph only |
| relation type | the type with the same name, already there or new, found as `relation.create` does |
| hidden default type | no type |
| position of a concept on a map, bend of a relation | `maps.node`, `maps.curve`, with the same numbers |
| color and text style of a concept on a map | the same in its `maps.node` |
| the ratings of the Review plugin, the last 20 of each concept | `review.answer` |
| other plugin data | not read |

- **It always adds**, with new ids, so importing twice makes two copies. Updating would mean choosing who wins when both apps changed a concept, too much for something done once or twice.
- **Built-in relation types** are saved with a code, such as `partOf`, so they get the name that was shown, in the language of the backup, or English if it has none. A name the person changed stays.
- **Left out and counted:** relations from a concept to itself, which the core refuses, and those that become identical because their types have the same name.
- **What isn't valid on a map is left out**, such as a place that isn't a number. A concept without a valid place gets an automatic one, but loses its color and style: they are in the same record, which needs a place.
- **Positions and bends need no conversion.** Only a bent relation that shares a side with others can move by some points, because the previous Nesso measured the bend from another place.
- **The host names the record types of Maps and Review here and nowhere else**, not as an example to follow, but because this code is deleted a few months after this app replaces the previous Nesso, and a way for plugins to take part in an import would outlive its only use. If the document doesn't have those types, a backup that needs them is refused whole: importing it again later would make a second copy.
- **Only the last format is read.** For an older one, the previous Nesso, once updated, makes a new backup.

### Saving

One SQLite database, through `rusqlite` with SQLite bundled, as OpenCode does on Rune. The document is read once into memory. A change goes to the core first; what it touched is then written by one background thread. So the caller never waits for the disk, except when opening and closing.

- There is no "Save" button. Each change is written in full or not at all, and those waiting share one transaction, with only the last version of each record: a queue empties quickly, and with a full disk a text that is too long can still be made shorter. A crash can lose the changes still waiting, normally only the last one, so it can leave part of an undo step made of many, such as a visit to a note.
- `Storage::open` receives the folder, the clock, and a function to call when saving starts or stops failing. It never chooses the folder itself, so tests never touch real data.
- A document has one owner, through a lock on its folder. SQLite's own lock isn't enough: it belongs to the file, which a restore replaces.
- `rusqlite` is used without its default features: they bring a dependency whose license `deny.toml` doesn't allow.

Settings, from a trial that killed the process, filled the disk, and pulled it out:

| Setting | Why |
|---|---|
| write-ahead log, `synchronous=FULL`, `fullfsync` | on macOS a plain `fsync` can lose or reorder writes in a power loss |
| exclusive lock | without it a disk that disappears can crash the app instead of returning an error |

### Files

The data folder is `nesso-rune`, in `~/Library/Application Support` on macOS and `~/.local/share` elsewhere: the current Nesso already uses `nesso`. `NESSO_DATA` names another one, for example to try something without touching real data. A debug build opens only that one, and otherwise says to set it: agents run such builds all the time, and must not reach the real document by mistake. `data_folder` gives the answer to whoever opens the document. `previous_folder` does the same for the backups to import: with `NESSO_DATA` it is `previous` inside that folder, so trying the import never finds real ones by itself.

```
nesso.db                                      the document
nesso.db-wal                                  SQLite's log, while open or after a crash
backups/nesso-2026-12-22T091500Z.db           one a day, UTC
backups/nesso.part                            a copy in progress, never taken for a backup
nesso-unreadable-2026-12-22T101500Z.db        set aside, with the files SQLite keeps next to it
nesso-unreadable-2026-12-22T101500Z-backups/  set aside by starting from empty
window.json                                   what the window remembers
```

The format version is SQLite's `user_version`, now 1. It also goes up when one of Nesso's record types is added or changes, because an older Nesso couldn't read it. So a document from a newer Nesso is recognized before reading it, instead of looking damaged. Adding `order` left it at 1, because no version of the app was out yet and the field is optional. Two tables:

| Table | Columns |
|---|---|
| `records` | `id`, `type`, `version`, `fields` |
| `record_types`, only those of plugins | `name`, `version`, `fields`, `key` |

All records share a table, so a new plugin doesn't change the format. A declaration stays when its plugin is uninstalled: without it the core can't tell what to do with the records left behind.

`fields` of a record is a JSON object:

| Value | JSON |
|---|---|
| text, yes/no | `"Memory"`, `true` |
| number | `12.5`, or `5.0` when whole |
| date | `1797930900000`, whole milliseconds since 1970 UTC |
| reference | `{"@id":"…"}` |
| an empty optional field | absent, never `null` |

Only the declaration tells a date from a number. `serde_json` needs its `float_roundtrip` option: without it, about 7% of the decimal numbers tried came back slightly different.

A declaration is written as in a plugin's manifest, always in the shortest form:

```json
{ "x": "number", "membership": { "ref": "membership" }, "color": { "type": "text", "optional": true } }
```

`key` is a list of names, empty for a type without a key.

### When something goes wrong

- **A write fails:** the document goes on from memory. What is waiting stays in order and is tried again at the next change, or with `retry`. The caller is told why, and when that changes. `close` gives the document back if it can't write everything, instead of losing it. After a disk is disconnected, trying again doesn't work even once it is back: the document has to be opened again.
- **The document doesn't open:** nothing in it changes, not even a log left by a crash, which SQLite would normally move into the file on closing. At most an empty `-wal` appears next to it. Every opening checks the whole file, about 14 ms for 30,000 records, because a damaged index would otherwise show up only when every write fails.

| Error code | Meaning |
|---|---|
| `in-use` | open here or in another process |
| `newer-format` | saved by a newer Nesso |
| `missing` | `nesso.db` is missing or empty, but its log or backups are there: opening an empty document would look like losing everything |
| `damaged` | something in the file isn't valid |
| `disk` | the system refused, for example for permissions: a backup wouldn't help |

### Backups

- One a day, keeping the last seven: after opening, or after the first change of a new day if the app stays open. The day is the UTC one, which needs no time zones.
- If the document is the same as in the latest backup, no other is made, so the seven are seven different versions. The documents are compared, not the files, which differ also after an undo or a restore. A latest backup that can't be read doesn't count.
- The copy is made with `VACUUM INTO`, under the name `nesso.part`. It must open as a document and be on disk, file and folder, before the oldest backup is deleted.
- If a backup fails, saving goes on and the caller is told. It is tried again with `retry`, at the next opening, or the next day, not at every change: with a full disk that would slow everything down.
- **Restoring** checks a copy of the backup, sets the document aside, and then puts the copy in its place. The files SQLite keeps next to the document move with it: a log left there would be applied to the restored one. If the computer stops halfway, the document is `missing`, and restoring again works. Nothing set aside is ever deleted.
- **Starting from empty** sets aside the document, if there is one, and then the backups, or those of the new document would replace them one by one. The backups go last, so until then they can still be restored.
- `recovery` says whether a document that didn't open can be replaced, which is only if it is `damaged` or `missing`, and finds the latest backup that can be read. Both ways of replacing it check again under the lock, and do nothing if it opens: another window may have replaced it in the meantime.

## Components

`crates/ui` holds everything that gives Nesso its look. It is not a port of `@nesso-how/ui`: Rune Kit already has most components, so the crate gives them our look and adds only what they lack. It knows neither the core nor the host: it receives values and reports events. Each component has a file in `src/components`, which says how it differs from Rune Kit's, and scenes in the gallery.

- **Theme.** `theme(dark)` is a Rune Kit theme with the current app's colors, sizes, and spacing. Only the values our components read are set; Rune derives the others.
- **Font.** Geist is the whole font, 169 KB, because the subset in Rune has no `ł`, `ż`, or Cyrillic.
- **Scene,** the plane of the map and the graph, is ours because Rune Kit lacks it. The curves of a layer are a single element, because one each costs much more. Zooming and moving don't draw it again, so they stay smooth however much it holds.

**Languages.** The interface is in English and Italian. All its texts, those of the app too but not those of plugins, which bring their own, are in `languages/nesso/en.json` and `it.json`, by key, and `rune-i18n` puts them in the program when it is built. The app speaks the first language of the system that it has, or English, chosen once at launch.

- **To add a text,** give it a key in both files and write `t!("the-key")`. `t!("create-name", name = query)` fills `{{name}}`, and `plural!("count.concepts", n)` picks between `count.concepts.one` and `.other`. An unknown key doesn't compile, and a test fails if a language lacks a text or has other placeholders. A placeholder that the code doesn't fill is only seen on screen: it stays empty.
- A text is a whole sentence, never pieces joined in the code, because their order and endings change with the language. `language::list` and `language::date` write lists and dates as the language does.
- The names people give are data and are never translated; "Untitled", for what has none, is a text.
- **To add a language,** list it in `languages/locales.json`, next to its file. On macOS it also needs a folder like `crates/app/it.lproj`, named in the `resources` of the bundle: without it the system shows its own dialogs, such as the one to choose a file, in English. The texts of the bundled plugins are in their code and manifest, where one that is missing shows in English and fails no test.
- Rune's own labels, such as those of the system's menus, come from the same files.

**Gallery.** A window with a scene per component in its states. It is an example, so it is never part of the app. To save a scene as an image, `--settle` is needed: a tree draws its rows only after it knows its height.

```sh
cargo run -p nesso-ui --example gallery -- --scene tree --settle --snap tree.png --theme dark --size 308x560
```

## App

`crates/app` is the program, `nesso`. Today it is only the window; the CLI and MCP come later. `NESSO_DATA=/some/folder cargo run -p nesso-app` opens it on another document.

`rune bundle -p nesso-app` makes the app to install, `target/bundle/Nesso Next.app`. The name, the id, and the green icon, set in `crates/app/Cargo.toml`, keep it apart from the current Nesso, so both can be installed. It is signed only for the computer that makes it, not by Apple. It ignores `--scene` and opens the real document, so agents don't open it.

| Rule | Checked by |
|---|---|
| The app takes controls only from `crates/ui` | the compiler: the app doesn't declare `rune-kit` |
| Colors come only from the theme, and the app doesn't build its own controls | `clippy.toml` in `crates/app` forbids building colors, making a box clickable, and styling its hover and press |

### The document in the window

- **Its phases** need no `Attempt`: each happens once at a time, so no answer can be taken for another.
- **Changes** all go through one function, which runs commands as the person and then redraws the window.
- **Errors** a person can meet are said in their language by `explain`, in `messages.rs`, from the code of the error. The others are for who writes plugins or shouldn't happen, and stay in English, as does the reason inside.
- **Closing** first saves the text being written, then waits for the disk, and asks whether to close anyway if something can't be saved. When the system is logging out or shutting down the window blocks until it is saved, because asking to wait would cancel the logout.
- **When the document doesn't open**, restoring a backup is never automatic, because it loses what changed after it.
- **Undo has two levels.** In a field it is the field's own. Outside, all that was written in one visit is one step; looking at another window doesn't end the visit. `finish_edit` saves what is left in a field before a change of selection, another command, or closing, so undo goes back in the order things were done. If saving is refused, the text stays in its field.
- **`window.json`** keeps how the window was left, and is written on closing while the document is still locked, so two windows never write it at once. What can't be read there keeps its default, without an error: nothing in it is worth one. On Wayland, Rune reports neither position nor size.

### Project, selection, and clipboard

- **The open project and the selection are app state,** and there is one selection for the whole window, so plugins work together without knowing each other. Selecting several is done by the app and not by the plugin, so every view that draws a scene has it.
- **The Delete key** takes a concept out of the open project, and deletes it if it is in no other, or concepts created by mistake would pile up in the graph. For the same reason, deleting a project also deletes the concepts found only there, unless the person keeps them. What would delete a concept from other projects asks first.
- **A relation type no relation uses** is hidden from the list, not deleted: with sync, another device could be creating a relation with it, which would then be lost.
- **Pasting in another project** brings the same concepts, because concepts are shared; pasting where they were copied creates new ones. No command copies a concept: `concept.create` and `relation.create` are enough.
- **Cutting only marks** the concepts, and the paste moves them in one undo step, so nothing is lost if it never comes.
- **The system's clipboard gets only the names,** for other programs. Which concepts they are stays in the app's memory, and they are pasted only if the clipboard still has those names, because otherwise something else was copied since. It is read off the UI thread, with an `Attempt`.

### Center

- **Plugins.** Maps and Review are inside the program, and are enabled each time a document opens, through the same function as any other. If one can't be, the others still are. One camera serves the window, because only one scene is shown at a time.
- **The chosen view** is app state, the same for every project. The tabs are there only when there are several.
- **When a button goes away nothing takes its focus.** Rune would give it to the next one, such as "New concept", which Space would then press.
- **A name written in the view** is the same draft as that of the panel, so it is saved in the same cases, by the same rules. The panel shows a copy of it meanwhile, because Rune would move the cursor between two fields of one text. Whether the view shows the concept is known only when drawing, since a new one isn't there before: that is when the name goes to the panel instead.
- **The field over a concept** has its color and font and zooms with it, but never under 100%, to stay readable. It grows with the name up to the width of the view, which moves to keep it whole.
- **The color picker** keeps the `onChange` it was opened with, which is about the records of that moment, so it closes when what is on screen changes.
- **The graph** is part of the app, not a plugin, for performance. Nothing of it is saved in the document. The same document always starts the same, because the first positions come from the ids. The layout compares every pair of concepts, which is simple and enough for hundreds: motion stays under 16.7 ms a frame with 400, takes about twice that with 2,000, and beyond that needs something else.
- **The filter of the graph** is app state. Hiding wins over including, and a concept disappears only when all its projects are hidden. Included projects are shown as rings around their concepts, and not on the relations as in the current Nesso, because colored lines would cover the arrows.
- **The import dialog** has its phases in one enum with one transition function, and reads files off the UI thread with an `Attempt`, because closing it or choosing another file leaves an answer nobody waits for.

### Notes

The field edits the Markdown itself and only hides its syntax, so what isn't touched never changes. What it doesn't format, such as tables and images, shows as it is written. So does a note over 100 KB, because it is formatted again at every letter.

### Scenes and tests

Each scene brings its own made-up document in a temporary folder, deleted when it ends, so `--scene` never opens the real one, nor touches `window.json`: `cargo run -p nesso-app -- --scene explorer`. The tests press keys and click in the same scenes, without a window.

- Its records always have the same ids, so two images of a scene differ only if something changed, except in `damaged`, which shows the time.
- Where something moves for a while, as in the graph, `--at 12` is needed instead of `--settle`.
- A `--script` holds a key such as Shift with `{"t":0.4,"modifier":"ShiftLeft","down":true,"mods":"shift"}`.
- Scenes and tests are in English whatever the system speaks; `NESSO_LANGUAGE=it` chooses the language.

**Measuring.** For agents, only when a change touches drawing or something else it times, such as opening, notes, and the search. It isn't a check, because times change from one computer to another, but a test that runs only when asked, on a made-up document of 2,000 concepts:

```sh
cargo test --release -p nesso-app measure -- --ignored --nocapture
```

## Maps

`plugins/maps` draws the map of a project. It uses only what every plugin can. It writes concepts, memberships, and relations, and its manifest asks for those permissions: a path for the app alone would be private access.

The project says **which** concepts are there, Maps **where** they are and how they look. Each project has one map.

| Record type | Fields | Key |
|---|---|---|
| `maps.node`: how a concept appears on a project's map | `membership`, `x`, `y`; optional `color`, `bold`, `italic`, `strikethrough` | `membership` |
| `maps.curve`: how far a relation is bent by hand | `project`, `relation`, `source` and `target` (the memberships of its two concepts), `bend` | `project`, `relation` |

Both types are declared in full from the start, because changing a declaration that has records needs a conversion.

- **`color`** is the name of a preset or `#rrggbb`, as in the current Nesso. The core knows only that it is a text, so one that is neither, as in a file edited by hand, is drawn as no color.
- **"Style on the map"** is the section with the color, bold, italic, and strikethrough, for all the selected concepts. A press gives the style to all of them, or takes it away if all have it. A color goes to all too, and the map shows it while it is being chosen. The color is one swatch and not a row of presets, because the panel can be 200 px wide. Each choice runs `maps.style` for each, one undo step. That command changes only what it is given, and `null` clears it. A concept without a saved position gets one, as after a drag.
- **A selected concept** has a thin border and a soft halo around it, which shows even on a color equal to that of the border. The same goes for the one an arrow is dragged to.
- **A map opens showing everything.** Where it was left isn't remembered.
- **A concept without a position** goes near one it is related to that has a position, however it joined the project. If the selected relation is one of its own, it goes near that one: it joined by being connected. Otherwise it gets the first free spot of a grid under the others. It keeps its place while the program is open. It isn't saved, because a view can't write: on a map where nothing was ever dragged, a new concept can take another's spot after a restart.
- **A drag** of a selected concept moves all the selected ones; one of another concept moves only that. It stays in the plugin until the release, which runs `maps.move` for each, one undo step. It also saves the positions still missing on that map, in the same step, so those no longer move after a restart. Esc gives it up.
- **Pasted concepts** look as on the map they come from, with their places, colors, text styles, and the bends of the relations between them. That map is read at the paste, not at the copy, so later changes count and nothing has to be kept. They keep their coordinates if none would be on another concept, otherwise they move together under the others. Each runs `maps.paste-concept`, which also takes a cut one out of its project, and `maps.bend` does the bends. Concepts already in the project stay as they are, and those that had no saved position get one, or the new ones would move them after a restart. A concept no longer on the first map gets its place as any other.
- **Copies pasted on the same map** have the look of the originals and the same bends, through the same commands and `maps.connect`. They keep their arrangement and move together down and to the right, 40 points at a time as in the current Nesso, but until none is on another concept. The map moves to have the pasted ones in view.
- **Cut concepts** are drawn faded, by a see-through rectangle of the background's color over each. With `opacity` on their own layers, lines would show through them, and a light name on a dark color would be hard to read.
- **A double click** on an empty spot creates a concept there with `maps.create-concept`, one undo step, and opens its name.
- **Hints.** An empty map says how to add the first concept, and one with concepts but no relations, under them, how to connect two.
- **Speed.** On an M4 Pro a frame takes about 12.5 ms while dragging one of 200 concepts with 300 relations. With 500 and 750 it is about 30, over the 16.7 of a smooth drag, and with 1,000 and 1,500 about 60. A letter in a note takes about 3 with the map of 200 open, because the map doesn't read notes and isn't drawn again; it took 14 when it was. At about 1,850 and 2,775 a map without saved places no longer opens: its first drawing takes more than the 250 ms a plugin has, a limit that a slower computer reaches with fewer. None of this is worth more code until real maps are that large.

**Relations.** Those between two concepts of the project are arrows, with their type on them. `curves.js` works out their lines from the places of the concepts at every drawing, so nothing about them is stored except a bend.

- **Several on one side** of a concept are spread along it, in the order of the concepts they go to.
- **Shared arrows.** Relations of the same type that leave or reach a concept on the same side share one labeled segment that branches, if the other concepts are far enough for it. There is no switch. Relations without a type share a segment without a label, and one bent by hand stays on its own. A click on a branch selects its relation; one on the segment, or on its label, selects them all, and only then is the segment drawn as selected.
- **Connecting.** The selected concept has a dot on its top right corner. Dragging it to another concept runs `maps.connect` and selects the relation, which has no type; if that relation is already there, it is only selected. On the empty part of a box it connects the concept to each of those in it, unless it is one of them. On an empty spot `maps.create-concept` and `maps.connect` create a connected concept there, and the cursor goes in its name. On the same concept nothing happens. Whatever it connects is one undo step.
- **Boxes.** Concepts at most 28 points apart, related to the same one by the same type in the same direction, get a box around them, with one arrow for all; relations without a type count as of the same one. `boxes.js` works them out at every drawing, before the lines, so nothing is saved, and a drag opens and closes them as it goes. Each concept only has to be near another of the group.
  - **When there is none.** If it would touch another concept, there is no box, not even a smaller one. Of two boxes that would touch, or that would share a relation, the one with more concepts stays. A bent relation stays out.
  - **Several arrows** go to one box if they are for the same concepts. A box counts as one concept in a shared arrow, so a branch can end there.
  - **The box** is see-through, with a dashed border, and behind everything. A click on its empty part selects its concepts, and dragging that moves them, or all those selected if they are among them.
  - **Its dot** is there when exactly its concepts are selected, and connects each of them, as that of a concept does. Relations already there are selected with the new ones. On one of its concepts or on another box nothing happens. While it is dragged, one line stands for all, as the arrow of a box does.
  - **Its arrow** is selected with any of its relations, and a click selects them all. It can't be bent, and it has a dot only at the concept, which moves them all. A branch that ends at a box has none: its other end is that of the shared arrow.
  - **The button** next to "Show everything", also with G, hides them all until pressed again or until the app closes.
- **Moving an end.** The selected relation has a dot at each end; in a shared arrow, only at that of the branch. The shared end has a dot when exactly the relations of that arrow are selected, and moves for them all. Dragging a dot to another concept runs `maps.move-end` for each, one undo step, and the relations keep their type. Nothing happens on an empty spot, on a concept at the other end of any of them, or if one of those relations already exists: all move or none does.
- **While a dot that connects or moves an end is dragged,** the line goes to the pointer, or to the concept or the box it can go to, which is outlined. Relations moved together still share a segment where there is room, but join another arrow only on release. Esc gives up.
- **Bending.** The selected relation has a dot in the middle, unless it is in a shared arrow or too short to have it apart from those at the ends. Dragging it runs `maps.bend` on release, one undo step; a double click straightens the relation, which deletes its curve. Esc gives up a drag.
- **`bend`** is how far the middle is from where it would be without it, as a part of the distance between the two ends. It is measured from the curve's own `source` to its `target`, not along the relation, so inverting a relation keeps the shape and flips only the arrowhead, without writing to the curve; the current Nesso straightens it instead. If the relation moves to another concept, the curve no longer matches and is ignored. For this `source` and `target` aren't part of the key. Bending it again updates that same curve.
- **Leaving the project.** A curve points to memberships, so removing a concept from the project also removes its curves, and undo brings them back, without any code for it.
