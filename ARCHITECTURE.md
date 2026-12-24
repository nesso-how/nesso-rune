# Architecture

What exists today, and why when the choice isn't obvious. What is still to build is in [PLAN.md](PLAN.md).

Each crate has a section below, and so does each plugin that comes with the program.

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

Whoever changes a document does it with a command, apart from importing, through `Storage::run`, or `Storage::transaction` for several as one undo step. `Storage::run` takes a command's id, its parameters as JSON, and the caller, that is author and permissions. `commands()` lists them all with their readable names and parameters: create, update, and delete for groups, projects, concepts, and relations; move for the first two; adding a concept to a project and removing it; undo and redo. What creates a record answers with its `id`, undo and redo with the `command` and its `author`, or `null` if there is nothing left, and the others with `{}`.

- They are few and general: less code, and less for an agent to learn. The cost is that undo says "update project", not "rename project".
- The record's fields come from the core's declarations, so the two can't drift apart. A reference is written as a plain id, since the parameter's type already says what it is.
- An update changes only the parameters it is given; `null` clears an optional one.
- Run on its own, a command leaves one undo step with its id, or none if nothing changed. The caller's author and permissions apply to everything it names, such as each concept `delete-orphans` deletes.
- The commands of a `Storage::transaction` all pass or none does, even if the caller ignores an error, and nothing goes to disk before the last one. Each sees what the ones before it did. Undo and redo can't be among them.
- A caller can give a `visit`, so that its changes join in the core. Plugins can't.
- It never asks for confirmation; the interface does, before running it.
- **New ids** come from SQLite's random numbers, seeded by the system, which avoids a dependency. The caller can also choose the id, to know it beforehand.
- **`concept.create` with a `project`** also adds the new concept to it, in the same step.
- **`group.move` and `project.move`** put an element before another one, or last without `before`. Without `group` a project stays in its own; `null` takes it out. Only they and the creation, which puts it last, set `order`, a number used only to sort: a move normally changes one record, with a number between its neighbors. The others in the same place are numbered again only when none is left there. What has no `order` comes last, by name; `ordered` gives the result. After a group is deleted, its projects mix with those without a group by number.
- **`delete-orphans`** also deletes the concepts that are in no other project. It is off unless given, so forgetting it loses nothing. It needs permission to read memberships. `orphans` lists those concepts, for whoever wants to show them first.
- **A relation's `type` is a name:** it reuses the type with that name, or creates it. Spaces around it and case don't count, but a type written exactly the same wins; among those that differ only in case it takes the first by id. An empty name removes the type. No command renames or deletes a type, so writing its name with a different case doesn't fix it, as in the current Nesso. Giving a name needs permission to read relation types, or the answer would tell which ones exist.
- **Undo and redo:** a person can do it to any change; an agent or a plugin only to its own, so it can't take back by mistake what a person has just done. Permissions wouldn't be enough: deleting a concept also takes records of plugins the agent can't write, and it couldn't undo that. In the result, `author` is `"person"`, `{ "agent": name }`, or `{ "plugin": name }`.

Errors are like the core's, with more codes, all in the host's `ErrorCode`.

### Plugins

`Plugins` holds the plugins that are enabled. `Plugins::enable` takes the files of one, reads its manifest, starts its code, and declares its record types. `Plugins::commands` and `Plugins::run` then cover Nesso's commands and theirs. `Plugins::views` and `Plugins::sections` list what they can show, and `Plugins::draw` draws one.

It is apart from `Storage` because a script stays on the thread that started it, while a document is opened and closed on another.

**The manifest** is the `nesso` field of `package.json`, so it can be read without running code:

```json
{
  "name": "nesso-plugin-review",
  "nesso": {
    "id": "review",
    "api": "0.1",
    "types": {
      "answer": {
        "version": 1,
        "fields": {
          "concept": { "ref": "concept" },
          "at": "date",
          "rating": "number",
          "comment": { "type": "text", "optional": true }
        }
      }
    },
    "read": ["concept"],
    "write": [],
    "commands": {
      "rate": {
        "label": "Rate a concept",
        "params": { "concept": { "ref": "concept" }, "at": "date", "rating": "number" }
      }
    },
    "views": { "review": { "label": "Review" } },
    "sections": { "schedule": { "for": "concept", "label": "Next review", "several": true } }
  }
}
```

- Only `id` and `api` are required. Anything unknown is refused, so a typing mistake isn't silently ignored.
- A field is `text`, `number`, `boolean`, `date`, or a reference, and required unless it says `"optional": true`. An optional reference is `{ "ref": "group", "optional": true }`. A record type with a key adds `"key": ["membership"]`.
- What the plugin declares has a short name, to which Nesso adds the plugin's id: `answer` becomes `review.answer`. So a plugin can't declare anything in another's name. Everywhere else names are full, even for its own types.
- The id can't be the first part of one of Nesso's commands, such as `project`, nor that of a plugin already enabled.
- A section says the record type it is about in `for`. With `several` it is also there when more than one is selected, and with `view`, such as `"view": "review"`, only while that view of the same plugin is shown.
- A label is a plain text, or one by language, such as `{ "en": "Review", "it": "Ripasso" }`, as in `nesso.text`.
- `read` and `write` list record types of Nesso; `write` includes reading. A plugin can always read and write its own types, and can't reach those of others.

**The code** starts from `init.js`, and exports a function for each command, view, and section, with the same name:

```js
const nesso = require("nesso");
const ui = require("@rune/ui");

module.exports = {
  commands: {
    rate: ({ concept, at, rating }) => {
      const id = crypto.randomUUID();
      const fields = { concept: { "@id": concept }, at, rating };
      nesso.apply([{ create: "review.answer", id, fields }]);
      return { id };
    },
  },
  views: {
    review: (view, ctx) => ui.text(nesso.get(ctx.project).fields.name),
  },
  sections: {
    schedule: (view, ctx) => ui.text(`${ctx.selection.length} to review`),
  },
};
```

| Function | What it does |
|---|---|
| `get(id, fields)` | gives a record as `{ id, type, fields }`, or `null` |
| `list(type, filter, fields)` | gives those of a type, by id; the filter, optional, is the fields they must have |
| `apply(operations)` | makes a batch of `{ create: type, id, fields }`, `{ update: id, fields }`, and `{ delete: id }` |
| `run(command, params)` | runs a command of Nesso and gives its result; undo and redo are refused, because they can't be part of another change. In an event it is different, see "Views and sections" |
| `select(ids, options)` | in an event, selects these records and no others; `[]` goes back to the project, and `{ rename: true }` puts the cursor in the name of the only one |
| `measure(text, style)` | gives the width of a line of text in points; the style, optional, has `size` and `bold`. Italic is as wide, because our font has none and Rune slants the upright one |
| `text(texts)` | gives the text in the language of the window, from one by language, such as `{ en: "Start", it: "Inizia" }`, or from a plain one, the same for all. It works anywhere, also in a constant at the top of a file |

- **English is required** in a text by language, and shows where a translation is missing. Each text is next to where it is used, so there are no files of messages, nor keys to keep aligned. The language is given to `Plugins::new` and stays the same as long as a plugin is enabled.
- Values are written as in the document on disk (see "Files"): a date is a number, a reference is `{ "@id": id }`. In an update, `null` clears a field. In the parameters of a command a reference is a plain id, as in Nesso's commands. `NaN` and infinity are refused.
- **The `fields` of `get` and `list`** are the names of those to give, such as `nesso.get(id, ["name"])`; without them, all. One that the record type doesn't have is an error, and an optional one that is empty is missing from the answer. In a view, ask only for what it uses: it is drawn again when any of them changes.
- A type with a key needs no `id` in `create`; any other does.
- An `update` needs a record that was there before its `apply`: one created in the same batch gets all its fields in `create`.
- The functions, except `text`, work only while one of the plugin's commands runs or one of its views or sections is drawn or used, and only a command can `apply`, so every change belongs to a command. A command can't be async, and fails if code it left for later calls them after it returned.
- A command is one undo step, and sees its own changes. **If one of its `apply` or `run` fails, the whole command fails and changes nothing, even if the code catches the error**: otherwise it could go on believing that something was done. `get` and `list` change nothing, so catching their errors is fine.
- An error thrown by these functions, except `text`, has a `code` and a `message`. A command that throws an error of its own fails with `plugin-failed`.
- The author of the changes is the plugin, also when a person starts the command, and only the plugin's permissions count. That is why, for now, only a person can run these commands: an agent could otherwise do what only the plugin may.

**Views and sections.** A view shows the open project in the center, a section what is selected in the right panel. They work in the same way, so what follows about a view holds for a section too. A view describes what to show, and Rune draws it. It receives `view`, Rune's own argument, which also says whether the theme is dark, and `ctx`, with the id of the open project, the `selection`, always a list, even for one record, and `cut`, the ids of the concepts of the project that are cut (see "Copy, cut, and paste"), so that a view can show it. A section gets in `selection` only the records of its type.

- It is called again when something it read changes, when `ctx` or the theme does, or after its plugin's code has run, as in an event or a command. There is nothing to declare, so nothing to forget: a view can't use a field it didn't ask for.
- **What it read** is counted by record type and field, not by record, which is simpler and never misses a change. So it is also called again when another record of the same type changes in a field it read, or is created or deleted. A filter counts as reading its fields, and a `get` that found nothing waits for that record. What was read once counts until the plugin is enabled again, because a view can keep a part drawn before.
- **While it is drawn it can only read.** An event, such as a click, can also `run` the commands of its plugin and `select`. Those start once the event is over, because the script can't run a command while it is running: so `run` gives no answer there, and what needs the id of a new record chooses it beforehand. All the commands of an event are one undo step, named after the first: if one is refused none changes anything, and the selection stays as it was, so it never follows a change that wasn't made. Each still has only the permissions it would have on its own. That is why a command needs no list in its parameters: to move five concepts, an event runs the same command five times.
- **A `console.error` during an event counts as that event failing**, also when the plugin wrote it itself: Rune only logs the error of an event, so Nesso can't tell the two apart. Use `console.warn` for anything else.
- **If a view fails while it is drawn**, the reason takes its place until `Plugins::retry`, and the other views, the sections, and the commands of the plugin still work. It is never tried again by itself, or a slow view would block the window at every change.
- **If an event fails**, Nesso does nothing of what it asked for and says why, and nothing stops: a script doesn't say which of its views an event came from. An event also fails if one of its `run` or `select` is refused and the code catches the error. It ends when its function returns, so what follows an `await` isn't part of it.
- **After either**, the script starts again, because its variables can be wrong, so all of them lose what they kept there.
- The rows of a `ui.virtualList` are drawn after the view has returned, when the document is no longer lent: read what they need before.
- The storage lends the document to the script only for that call. If something held it longer, the next change would have to copy it all; it panics instead, so that a test finds it.
- The caller of `Plugins::new` gives the colors and the elements a view can use besides Rune's.

**The sandbox** is PsychoScript, through `rune-psychoscript`. A plugin reaches no files, network, or processes. It can use 64 MB, and 250 ms at a time; past either limit its command fails and it starts again, losing its variables. Otherwise it starts once and keeps them. The crate brings about 130 others, most of Rune, though the host opens no window.

Scripts run on the window's thread, because Rune builds the interface there and a view gives it elements directly. So a slow plugin delays the window, by 250 ms at most, except in the cases listed in the risks of `PLAN.md`.

**When a plugin can't be enabled**, the error says what to fix, and the document stays open with the plugin's records as they were. This also happens when a declaration changes and there are records of the old one: converting them isn't built yet.

### Importing from the previous Nesso

"Previous" is the Nesso before Rune, which `PLAN.md` calls current. The host reads one of its backup files, the only ones that hold every map with its groups, and never touches its data. It takes two steps, so that the window can show what would come in before anything changes:

1. `import::read` checks a file and gives its date, how many groups, projects, concepts, and relations it would add, and how many relations it leaves out. It needs no document, so it can run away from the UI thread. `import::latest` finds the latest automatic backup, only in the folder the previous Nesso uses now: an older one elsewhere could pass for the latest.
2. `Storage::import` adds it all as one undo step named `import`, or nothing.

| Previous Nesso | Here |
|---|---|
| map, with name, notes, and pin | project |
| map group | group |
| concept and its notes | concept, shared between projects as it was between maps; one on no map stays in the graph only |
| relation type | the type with the same name, already there or new, found as `relation.create` does |
| hidden default type | no type |
| position of a concept on a map, bend of a relation | `maps.node`, `maps.curve`, with the same numbers |
| color and text style of a concept on a map | the same in its `maps.node` |
| plugin data | not read |

- **Groups and projects** keep their order, after those already there. Pinned maps had an order of their own, which is lost: here pinned projects follow the Explorer.
- **It always adds**, with new ids, so importing twice makes two copies. Updating would mean choosing who wins when both apps changed a concept, too much for something done once or twice. Changes made in one app don't reach the other.
- **Built-in relation types** are saved with a code, such as `partOf`, so they get the name that was shown, in the language of the backup, or English if it has none. A name the person changed stays. The hidden default is recognized only if it is the built-in one: which other type is hidden depends on a plugin, and the backup doesn't say.
- **Left out and counted:** relations from a concept to itself, which the core refuses, and those that become identical because their types have the same name.
- **Positions and bends need no conversion:** in both apps a position is the top left corner of a box, which on a computer has the same size, and a bend is measured from the source to the target with the same formula and sign. The previous Nesso measured it from where the ends were after spreading them along their side, so a bent relation that shares a side can move by some points.
- **What isn't valid on a map is left out**, such as a place that isn't a number, an unknown color, or a bend of a relation that isn't there. A concept without a valid place gets an automatic one, but loses its color and style: they are in the same record, which needs a place. Numbers must also be finite in 32 bits, which is what a scene has. When two bent relations become one, the first bend stays.
- **The host names the record types of Maps here and nowhere else**, not as an example to follow, but because this code is deleted a few months after this app replaces the previous Nesso, and a way for plugins to take part in an import would outlive its only use. If the document doesn't have those types, because Maps never started there, a backup with positions is refused whole: importing it again later would make a second copy.
- **Only the last format is read.** For an older one, `older-format` says to make a new backup with the previous Nesso updated, which already knows how to convert it. A newer one is `newer-format`, and a file that isn't a valid backup is `damaged`.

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

`crates/ui` holds everything that gives Nesso its look. It is not a port of `@nesso-how/ui`: Rune Kit already has most components, so the crate gives them our look and adds only what they lack. It knows neither the core nor the host: it receives values and reports events.

- **Theme.** `theme(dark)` is a Rune Kit theme with the current app's colors, sizes, and spacing. Only the values our components read are set; Rune derives the others.
- **Colors a person can choose.** `chosen_color` has the current app's eight presets, light and dark, and reads `#rrggbb`. `text_on` gives the text to put on one: that of the light or of the dark theme, moved toward black or white where its contrast would be under 4.5.
- **Font and icons.** Geist and the Lucide icons in use, each with its license in `assets/`. Geist is the whole font, 169 KB, because the subset in Rune has no `ł`, `ż`, or Cyrillic.
- **Components.** Each has a file in `src/components`, which says how it differs from Rune Kit's, and scenes in the gallery.
- **Scene.** A plane without edges, with layers of rectangles, curves, arcs, triangles, and texts, which Rune Kit lacks; the geometry of its zoom is Rune Kit's. The wheel and two fingers zoom, a drag on the empty space moves the plane, and a click or a drag on a rectangle or a curve with an id is reported to the caller. The curves of a layer are a single element, because one each costs much more. Zooming and moving don't draw it again, so they stay smooth however much it holds. A caller can also ask to know what is under the pointer, to hide texts too small to read, to keep those over other shapes readable with an edge around the letters, and to keep in view what it says while it moves, until the person moves the plane. `with_controls` puts over it a button that shows everything again, next to those of the caller, and the zoom as a percentage, which changes without drawing anything else again.

**Languages.** The interface is in English and Italian. All its texts, those of the app too but not those of plugins, which bring their own (see "Plugins"), are in `languages/nesso/en.json` and `it.json`, by key, and `rune-i18n` puts them in the program when it is built. The app speaks the first language of the system that it has, or English, chosen once at launch.

- **To add a text,** give it a key in both files and write `t!("the-key")`. `t!("create-name", name = query)` fills `{{name}}`, and `plural!("count.concepts", n)` picks between `count.concepts.one` and `.other`. An unknown key doesn't compile, and a test fails if a language lacks a text or has other placeholders. A placeholder that the code doesn't fill is only seen on screen: it stays empty.
- A text is a whole sentence, never pieces joined in the code, because their order and endings change with the language. `language::list` and `language::date` write lists and dates as the language does.
- The names people give are data and are never translated; "Untitled", for what has none, is a text.
- **To add a language,** list it in `languages/locales.json`, next to its file. On macOS it also needs a folder like `crates/app/it.lproj`, named in the `resources` of the bundle: without it the system shows its own dialogs, such as the one to choose a file, in English. The texts of the bundled plugins are in their code and manifest, where one that is missing shows in English and fails no test.
- Rune's own labels, such as those of the system's menus, come from the same files.

**Gallery.** `cargo run -p nesso-ui --example gallery` opens a window with a scene per component in its states, and the right panel on sample data. It is an example, so it is never part of the app. To save a scene as an image, `--settle` is needed: a tree draws its rows only after it knows its height.

```sh
cargo run -p nesso-ui --example gallery -- --scene tree --settle --snap tree.png --theme dark --size 308x560
```

## App

`crates/app` is the program, `nesso`. Today it is only the window, with the Explorer, the map of the open project, and the details of its concepts; the CLI and MCP come later. `NESSO_DATA=/some/folder cargo run -p nesso-app` opens it on another document. Scenes and tests are in English whatever the system speaks, so they look the same on every computer; `NESSO_LANGUAGE=it` chooses the language, for scenes too.

`rune bundle -p nesso-app` makes the app to install, `target/bundle/Nesso Next.app`. The name, the id, and the green icon, set in `crates/app/Cargo.toml`, keep it apart from the current Nesso, so both can be installed. It is signed only for the computer that makes it, not by Apple. It ignores `--scene` and opens the real document, so agents don't open it.

- **The document** has four phases, `Opening`, `Open`, `NotOpen`, and `Closing`, with one transition function, `step`. Opening, also after replacing the document, and closing run off the UI thread. They need no `Attempt`: each happens once at a time, so no answer can be taken for another.
- **Changes** all go through one function, which runs a command of the host or of a plugin, or several of the host as one undo step, as the person and then redraws the window from the document. If the command is refused, a notice says why until it is dismissed.
- **Errors** come from the host in English, because it doesn't know the language of the window. `explain`, in `messages.rs`, gives those a person can meet in their language, chosen from the code of the error. The reason inside, such as "database or disk is full", stays in English, as do the other errors, which are for who writes plugins or shouldn't happen.
- **When saving fails**, a notice stays until everything is saved, with the reason and "Retry". A failed backup has its own.
- **Closing** first saves the text being written, then waits for the disk. If something can't be saved, the document stays open and the window asks whether to close anyway. While it is still opening there is nothing to lose, so it quits at once. When the system is logging out or shutting down the window blocks until it is saved, because asking to wait would cancel the logout.
- **When the document doesn't open**, the window says why. If it is damaged or missing, "Restore" puts back the latest backup that can be read, whose date is shown on the person's clock. It is never automatic, because it loses what changed after that backup. "Start from empty" is for who has no backup, or doesn't want it; it asks first if there is a backup that can be read. If either fails, the document is opened again as it is now, so the window offers what can still be done. In the other cases, such as a document open elsewhere or from a newer Nesso, the person can only quit.
- **The window remembers** the open project, the widths of the panels and whether each is hidden, the theme if the person chose one, the filter of the graph and the groups closed there, and its own position and size in `window.json`, written on closing, while the document is still locked, so two windows never write it at once. What can't be read there keeps its default, without an error: nothing in it is worth one. It is read before the window exists, because the window needs its place to open there. If no screen shows that place any more, Rune keeps only the size. Full screen isn't remembered: the window goes back to the size it had before. On Wayland, Rune reports neither position nor size.
- **Undo and redo** get only the keys that the focused control didn't take, so a text field keeps its own undo. Their buttons, in the header of the center before "New concept", always act on the document, because the graph and every view change the same one; what is being written is saved first.
- **F** shows everything on the map or the graph, as the button at their bottom left does. Like the other keys it reaches only what has no focused field or dialog, and it does nothing while a menu is open. The letters that plugins give to their buttons (`shortcut`) work in the same places, but not with a modifier.

**Title bar.** The headers of the Explorer and of the center take its place, as tall as it is, so the content reaches the top. Rune says how much of the row the system's buttons take: nothing in full screen, or where Linux keeps its own title bar. Notices are in the center, below its header, so they never cover those buttons. The window is never narrower than 780 points, so that at their first widths both panels and the center fit without hiding any. If the panels are made wider, the center cuts what doesn't fit, so its header never covers the right panel.

**Hiding the panels.** A button in the header of the Explorer hides it, and another at the end of the header of the right panel hides that. While a panel is hidden its button is in the header of the center, at the same place, and the header leaves the room for the system's buttons there. A panel comes back as wide as it was. It also comes back by itself when the cursor goes to one of its fields, as with "New concept", a new relation, or "New project", and the right one when a concept is chosen in the search, but not when something is only selected: whoever hid it wants the room. Dragging its border never hides it.

**Explorer.** Two levels, group → project: no nested folders and no files. Pinned projects come first, then the groups, then the projects without one, in the order the person gives them; the pinned ones follow it too, so they can't be moved there. A pinned project also appears in its group; when open, only the row in the group is highlighted. An icon at the bottom switches between light and dark; until it is pressed, the window follows the system. "New group" and "New project" are icons at the right of its header, and create the record at once, with the cursor in its name; until it has one it reads "Untitled". Dragging a row, or "Move up" and "Move down" in its menu, changes the order; a project can also be dragged to another group or out of them, and the title for projects without a group appears for that even when there are none. A project dropped on a title goes last there. The menu of a row can also rename, pin, move to a group, and delete, as in the current Nesso, and "Show on graph" opens the graph with only that project included. Deleting a project also deletes the concepts found only there, with a checkbox to keep them: concepts created by mistake would otherwise pile up in the graph.

**Plugins.** Maps, the one that comes with the program, is inside it, and is enabled each time a document opens, through the same function as any other. If it can't be, a notice says why. The app gives views and sections three things:

- **Colors** by name, `background`, `surface`, `text`, `muted`, `border`, `line`, and `primary`, so that they follow the theme. `line` is for lines, on which `border` would be too faint. For what a person colors there are also eight presets, `neutral`, `sand`, `peach`, `rose`, `sage`, `mint`, `sky`, and `lavender`, which follow the theme too, and any `"#rrggbb"`, the same in both themes.
- **`ui.scene(props, buttons)`**, the scene of `crates/ui`, with buttons next to the one that shows everything. One camera serves the window, because only one scene is shown at a time. So only a view can have one: a scene in a section would move the map too, so it is an error there, and in the rows of a `ui.virtualList`, which are drawn after the view has returned.
- **`ui.button({ icon, label, pressed, shortcut, onPress })`**, a button with an icon, `bold`, `italic`, `strikethrough`, or `group`, and its label as a tooltip. `pressed` is `true`, `false`, or `"mixed"`, for what only some of the selected records have: then it has an edge, and the tooltip adds "(only some)". `shortcut`, optional, is a letter that presses it while it is on screen, and shows in the tooltip. The app's own F comes first, and of two buttons with the same letter the last one drawn has it. Other values are errors. More icons, and buttons that aren't on or off, come with the first plugin that needs them.
- **`ui.color({ label, color, onChange })`**, a button with a swatch and the name of its color, which opens a color picker. `color` is a preset, `"#rrggbb"`, `"mixed"`, or nothing. `onChange({ phase, color })` gets `move` for a color to show without saving it, then `end` with the choice, or `cancel`. "No color" is an `end` without `color`.

**The color picker** has "No color" and the presets, then a square, the hue, and the code. A drag, or a whole code in the field, is a `move`; the release, Enter, leaving the field, or closing the picker is the `end`. Presets and the arrow keys choose at once. Esc during a drag is a `cancel`, otherwise it closes the picker, as a click outside does. While it is open, no key reaches the document. It keeps the `onChange` it was opened with, which is about the records of that moment. So it closes with a `cancel` if the open project, the selection, the view, or the closed sections change. It closes also if a script starts again after a failure, but that script gets no `cancel`: it has forgotten the color it was trying.

```js
ui.scene({
  layers: [
    { type: "rects", points: [x, y, width, height, …], color, radius, border: { width, color }, ids, drag },
    // The start, its control point, that of the end, and the end.
    { type: "curves", points: [x1, y1, cx1, cy1, cx2, cy2, x2, y2, …], width, color, ids, drag },
    { type: "triangles", points: [x1, y1, x2, y2, x3, y3, …], color },
    { type: "texts", points: [x, y, …], texts, width, color, size, bold, italic, strikethrough },
  ],
  fit,    // a text: when it changes, every rectangle with an id is brought into view
  reveal, // [x, y, width, height], brought into view when it changes, zooming out if it doesn't fit
  onClick({ id, x, y, double }) {},
  onDrag({ phase, id, x, y, dx, dy }) {}, // phase is "move", "end", or "cancel"
  onPaste({ concepts, from, cut }) {}, // see "Copy, cut, and paste"
});
```

Each layer is over those before it. `id` is `null` on the empty space, where dragging moves the plane. The view hears of neither a click with Cmd, Ctrl, or Shift nor a drag with Shift from there: with those the app selects several (see "Selection").

- **`ids`** go with the shapes in order, and only a shape with one reacts to the pointer. A click takes the nearest curve within 9 points of the screen, so a thin line is as easy to take at any zoom, unless there is a rectangle under the pointer in the same layer or in one over it: then it takes the topmost rectangle.
- **A shape that stands for several records,** such as a line they share, has a list of ids in `ids` instead of a text: `ids: ["a", ["b", "c"]]`. `onClick` and `onDrag` get as `id` what was in `ids`, that text or that list. With Cmd, Ctrl, or Shift a click adds them all to the selection, or takes them away if all are already selected.
- **`drag: false`** is for what can only be clicked: a drag that starts there moves the plane.
- **`opacity`**, from 0 to 1, is for any layer. It fades each shape on its own, so where two overlap both show.
- **Rectangles without a `color`** aren't drawn but still react, to make something small easier to grab.
- **`color: { on: color }`**, only for texts, is light or dark, whichever is easier to read on that color, so a plugin doesn't compute contrast. With a preset it is the same as `text`.
- **`border`** is optional, and drawn inside the rectangle. It is never thinner than a pixel, so it shows on all sides at any zoom, while a larger rectangle under another can lose some.
- **Wrong values.** An unknown type or color, a point that isn't a finite number, an opacity that isn't a number from 0 to 1, an id that is neither a text nor a list of at least one text, or a missing color stop the view with an error that says what a layer can be. Points left over after the last whole shape are ignored, and so are valid ids without a shape. A size, a width, or a text style of the wrong kind counts as not given.
- **Size.** Rune passes at most 65,536 values to a scene, counting every number, text, list, and object. All the points of a layer count as one, because the host's `entry.js` turns them into bytes, which a plugin doesn't see. A scene that is too large stops the view with an error that says so, instead of losing what is over.

**Center.** The open project, in the first view a plugin has, today the map. If the view fails, its space says why and offers "Try again", and the rest of the window works. If one of its events fails, a notice says why, and a drag in progress is given up, or it would fail again at every movement. If only a command it asked for is refused, the drag goes on, because the next movement can ask for one that isn't. "New concept" creates one without a name, selects it, and puts the cursor in its name in the panel. With no projects and no concepts, the center asks "What are you studying?" and offers "New project" and "Import from Nesso".

**Graph.** Every concept, also those in no project, in the center when no project is open: "Graph" in the Explorer, whose row says how many concepts there are, opens it, and so does the end of an import. It is part of the app, not a plugin, for performance. A bubble is larger the more relations it has, and the concepts of one project gather. A click selects a concept, highlights its neighbors, and shows it in the panel, or selects a relation by its line; a double click opens the first of its projects, as the search does. The types of relations show only near the selected concept or the one under the pointer. With nothing selected the panel has the filter. Names and notes can be edited there, but creating a concept needs an open project. Positions, also after dragging a bubble, and the camera last until the app closes: nothing is saved in the document. The same document always starts the same, because the first positions come from the ids.

**Filter of the graph.** The panel lists the groups with their projects, in the order of the Explorer, then the projects without a group, then the concepts in no project. It is app state, in `filter.rs`, which knows nothing of the window.

- **A click on a row** includes it, and another takes it out. What is in no included row fades. With the pointer or the focus on a row, only what is in it stands out, unless it is hidden.
- **The eye** hides a row. A concept disappears, with its relations, only when all its projects are hidden, and stays while it is selected. Hiding wins over including, also for a group and its projects.
- **Rings.** Each included project has a color, in a ring around its concepts, split among those that share one, and in its row. An included group has none: many projects would need more colors than can be told apart. Relations have no color, unlike in the current Nesso, because the rings already say it and colored lines would cover the arrows. A dashed border means that a concept is in no project, with or without a filter.
- **Nothing moves** when the filter changes. F and "Show everything" then fit what matches, or all that is visible if nothing does, and the camera keeps to that until the next time.
- **A button** next to "Show everything", only with a filter, says how many projects are included and hidden, and clears it: with a concept selected the panel isn't there to say it.

The layout moves one step a frame on the UI thread, and once it is still no frame is drawn; only a change to concepts, relations, or memberships starts it again. It compares every pair of concepts, which is simple and enough for hundreds: motion stays under 16.7 ms a frame with 400, takes about twice that with 2,000, and beyond that needs something else.

**Selection.** A project is opened; a concept, or a relation between two of its concepts, is selected, or several of them, of both kinds. Both are app state. Opening another project clears the selection, except from the projects listed in the panel, which keep it. A view reads the selection and changes it, and there is only one for the whole window, so plugins work together without knowing each other. What leaves the open project, also through undo, is no longer selected, and neither is a relation when one of its concepts does; the rest stays. Concepts and relations can also be selected without an open project: on the graph, by the search, which finds concepts that are in none, and by deleting the open project, which keeps selected what still exists.

Several are selected in the same way on the map and on the graph, by the app and not by the plugin, so every view that draws a scene has it:

- **A click with Cmd, Ctrl, or Shift** adds one, or takes it out; on what stands for several, all of them. On the empty space it changes nothing, while a plain click there clears the selection, as Esc does.
- **Dragging with Shift** from the empty space draws a rectangle, which on release selects in place of what was selected, so Esc in the middle gives it up. On the map it takes the concepts wholly inside and the relations among them; on the graph, only the concepts, because there the lines cross everywhere.
- **Cmd+A** selects everything in the open project, or all that the filter doesn't hide in the graph.

**Copy, cut, and paste.** Cmd+C, or "Copy" in the "…" menu, copies the selected concepts, with those at the ends of the selected relations, also from the graph. Cmd+V adds them to the open project and selects them, in one undo step. In another project they are the same concepts, because concepts are shared, so their relations come along, and those already there are only selected. Those deleted since are skipped.

- **Pasting where they were copied** creates new concepts, with the same name and note, and the relations between them, with their types, but not those to others. What plugins attached to them isn't copied, apart from what the view copies. Each paste makes more. One that has left the project since joins it again instead. No command copies a concept: `concept.create` and `relation.create` are enough, and a command for several would need a list in its parameters.
- **Cutting,** with Cmd+X or "Cut" in the same menu, only marks the selected concepts of the open project; relations are ignored. The paste adds them to the other project and takes them out of the first in one undo step, so nothing is lost if it never comes. After it they count as copied from the project they are now in, so pasting again there makes copies. Pasted in their own project, they are only selected.
- **A cut ends** with its paste, with another copy or cut, or with Esc, which leaves nothing to paste. Esc first gives up a drag or closes what is open, then ends the cut, then clears the selection. If the cut is in another project, where nothing shows it, the selection goes first. What another program copies is noticed only at the paste, which then ends the cut. If a paste is refused, the cut stays.
- **The view decides how to paste,** if it gives `onPaste` to `ui.scene`: only it knows what it keeps about a concept. It gets the ids of the `concepts`, the project they come `from`, missing if they were copied from the graph or if it was deleted, and whether they were `cut`; then it is up to the view to take them out of there, unless that is the open project. It is also up to the view to make copies when `from` is the open project and they weren't cut. As in any event, what it does is one undo step or nothing. Without `onPaste` the app does it.
- **The system's clipboard gets only the names**, one per line, for other programs. Which concepts they are stays in the app's memory until it closes, and they are pasted only if the clipboard still has those names, because otherwise something else was copied since. If it is empty or can't be read, nothing is pasted and a notice says so.
- **It is read off the UI thread**, with an `Attempt`. An answer that comes after another project was opened, or with a dialog or a menu open, pastes nothing.
- **Fields, dialogs, and menus** keep these shortcuts for themselves.

**Search.** Cmd+K, or "Search" at the top of the Explorer, finds projects and concepts by name, up to eight of each. Until something is typed it lists the first eight projects as the Explorer does, so it also serves to change project. The whole name comes first, then its start, any part of it, and every word in any order; among equals, the usual order stays. A concept opens in the open project if it is there, otherwise in the first of its projects. "Add to project" is the same dialog with only the projects the concept isn't in, and leaves the open project as it is. Results show no colors: a color belongs to a concept on one project's map. While it is open, no key reaches the document. Typing "import" also lists "Import from Nesso", the only command there.

**Connecting.** "Connect to…", in the menu of a concept of the open project and with Cmd+L, is the same dialog again: the concepts of the project first, then the others, and last "Create" with the name typed. It then selects the relation, which goes from the concept that was selected and has no type, and puts the cursor in its type, so connecting needs no mouse. A concept from outside, or a new one, joins the project in the same undo step. If that relation is already there it is selected, instead of refused, and a concept from outside still joins. The command isn't among the panel's connections, which are for moving around. It is the only way to reach a concept that the map doesn't show.

**Import.** The dialog looks for the latest backup of the previous Nesso and shows its date and contents before anything changes; another file can be chosen. It says that the previous Nesso stays as it is, that later changes there won't arrive, that importing again adds a second copy, and what is left out. Its phases, `Closed`, `Reading`, `Ready`, `NotFound`, and `Failed`, are one enum with one transition function. Files are read off the UI thread with an `Attempt`, because closing the dialog or choosing another file leaves an answer nobody waits for. Afterwards no project is open, and a toast offers to undo the whole import for ten seconds, or until the next change: "Undo" would then undo that one instead.

**Right panel.** The details of the selected concept or relation, or of the open project if there is none; without either there is no panel. For several see below. Esc, or the project's name at the top, goes back to the project. It shows the name and the note, and for a concept its connections and the projects it is in, with "Add to project" under them. For a relation it shows the type, the concepts it goes from and to, with a button that inverts them, and the projects with both, since changes apply there too. The note grows with its text up to 320 points and then scrolls on its own, so what is below it stays close. If the rest is still too tall, the panel scrolls too. It can shrink to 200 points.

- **Note.** Its Markdown shows formatted: bold, italic, code, strikethrough, headings, quotes, lists, checkboxes, and links, which open with ⌘-click. The syntax is only hidden, and comes back where the cursor is, on the whole line for headings, quotes, and list items. The field edits the Markdown itself, so what isn't touched never changes. Everything else, such as tables, images, and code blocks, shows as it is written. So does a note over 100 KB, because it is formatted again at every letter.
- **Writing in the note.** Return in a list starts the next item, and in an empty one ends the list. Tab and Shift+Tab move the selected items, with those in them; elsewhere Tab leaves the note. Items added or moved don't change the numbers written after them, so numbered lists show their numbers in order, whatever is written. A click ticks a checkbox. The shortcuts, also in the context menu, act on the selection, line by line if it is on several, or on the word the cursor is in. They do nothing if the result wouldn't be that format, as when the selection ends in the middle of a link. An address pasted over a text makes it a link; anything else is pasted as plain text. A pause of a second starts a new undo step in the field.
- **Saving.** The note is saved at every change, and the name on leaving its field or the window. `finish_edit` saves what is left, such as a letter still being composed, before a change of selection, another command, or closing. So undo goes back in the order things were done. If saving is refused, the text stays in its field and the selection doesn't change. Esc in the name gives up the change, and an empty name is ignored; Esc in the note only leaves it.
- **Undo** has two levels. In a field it is the field's own, and never goes past it. Outside, all that was written in one visit is one step; looking at another window doesn't end the visit.
- **Connections** are for moving around: clicking one opens the other concept. They are in two lists, "Connects to" and "Connected from", so that the title gives the direction and every row reads the same way: the other concept, then the type in gray, which goes under it if it doesn't fit beside it. A list without connections isn't there. Concepts outside the project come last in their list, in gray, and can't be opened. A relation is selected on the map or on the graph.
- **Several records.** The panel shows how many concepts and relations are selected. Only concepts: also their names, where clicking one selects only that one, and their projects, with how many of them each contains; opening one of those keeps selected the ones it contains. Only relations of the same type: the type, and a button that inverts them, each for all of them at once. What makes sense for one record, such as "Connect to…", isn't there.
- **Sections of plugins** come after the app's, each for the records of its type among those selected, also with others of another type. A click on its title closes it, until the program closes; a closed one runs no code. One that fails says why in its own space, with "Try again".
- **Relation types.** A type no relation uses is hidden from the list, not deleted: with sync, another device could be creating a relation with it, which would then be lost. Typing its name again brings it back.
- **Deleting** keeps concepts created by mistake from piling up in the graph. The Delete key takes a concept out of the open project, and deletes it if it is in no other. A relation is deleted without asking, because undo brings it back. In the "…" menu, "Remove from project" always keeps it, and "Delete concept" deletes it everywhere, asking first if it is in other projects. With several selected the same rules apply to each, all in one undo step, and the question, asked once, says that some are in more than one project. It also asks if a project is left without concepts, with a checkbox to delete that project too, off at first; the Delete key leaves such a project without asking, or it would ask at every last concept. "Remove from project" is there only if no relation is selected. Without an open project the Delete key does nothing. The Explorer keeps the Delete key for itself, so that it never deletes a concept while a project is highlighted.

| Rule | Checked by |
|---|---|
| The app takes controls only from `crates/ui` | the compiler: the app doesn't declare `rune-kit` |
| Colors come only from the theme, and the app doesn't build its own controls | `clippy.toml` in `crates/app` forbids building colors, making a box clickable, and styling its hover and press |

**Scenes and tests.** Each scene brings its own made-up document in a temporary folder, deleted when it ends, so `--scene` never opens the real one, nor touches `window.json`: `cargo run -p nesso-app -- --scene explorer`. Its records always have the same ids, so two images of a scene differ only if something changed, except in `damaged`, which shows the time. Where something moves for a while, as in the graph, `--at 12` is needed instead of `--settle`. A `--script` holds a key such as Shift with `{"t":0.4,"modifier":"ShiftLeft","down":true,"mods":"shift"}`. The tests press keys and click in the same scenes, without a window.

**Measuring.** For agents, before and after touching these parts: how long it takes to open a made-up document of 2,000 concepts, write a letter in a note and in the search with a map of 200 concepts open, drag one of those and all of them, select one and all, make them all bold, cut and paste them, paste copies of them, zoom that map, move the graph of them all, also with three projects included, preview another there, and import a backup. Letters are timed until the window has drawn them, except for the work of the graphics card. It isn't a check, because times change from one computer to another. It is a test that runs only when asked, so it uses the window of the tests and is never part of the app:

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
- **A selected concept with a color** keeps it inside the border, with the background in between, so the border shows even on a color equal to its own. The same goes for the one an arrow is dragged to.
- **A map opens showing everything.** Where it was left isn't remembered.
- **A concept without a position** goes near one it is related to that has a position, however it joined the project. If the selected relation is one of its own, it goes near that one: it joined by being connected. Otherwise it gets the first free spot of a grid under the others. It keeps its place while the program is open. It isn't saved, because a view can't write: on a map where nothing was ever dragged, a new concept can take another's spot after a restart.
- **A drag** of a selected concept moves all the selected ones; one of another concept moves only that. It stays in the plugin until the release, which runs `maps.move` for each, one undo step. It also saves the positions still missing on that map, in the same step, so those no longer move after a restart. Esc gives it up.
- **Pasted concepts** look as on the map they come from, with their places, colors, text styles, and the bends of the relations between them. That map is read at the paste, not at the copy, so later changes count and nothing has to be kept. They keep their coordinates if none would be on another concept, otherwise they move together under the others. Each runs `maps.paste-concept`, which also takes a cut one out of its project, and `maps.bend` does the bends. Concepts already in the project stay as they are, and those that had no saved position get one, or the new ones would move them after a restart. A concept no longer on the first map gets its place as any other.
- **Copies pasted on the same map** have the look of the originals and the same bends, through the same commands and `maps.connect`. They keep their arrangement and move together down and to the right, 40 points at a time as in the current Nesso, but until none is on another concept. The map moves to have the pasted ones in view.
- **Cut concepts** are drawn faded, by a see-through rectangle of the background's color over each. With `opacity` on their own layers, lines would show through them, and a light name on a dark color would be hard to read.
- **A double click** on an empty spot creates a concept there with `maps.create-concept`, one undo step, and puts the cursor in its name.
- **Hints.** An empty map says how to add the first concept, and one with concepts but no relations, under them, how to connect two.
- **Speed.** On an M4 Pro a frame takes about 12.5 ms while dragging one of 200 concepts with 300 relations. With 500 and 750 it is about 30, over the 16.7 of a smooth drag, and with 1,000 and 1,500 about 60. A letter in a note takes about 3 with the map of 200 open, because the map doesn't read notes and isn't drawn again; it took 14 when it was. At about 1,850 and 2,775 a map without saved places no longer opens: its first drawing takes more than the 250 ms a plugin has, a limit that a slower computer reaches with fewer. None of this is worth more code until real maps are that large.

**Relations.** Those between two concepts of the project are arrows, with their type on them. `curves.js` works out their lines from the places of the concepts at every drawing, so nothing about them is stored except a bend.

- **Several on one side** of a concept are spread along it, in the order of the concepts they go to.
- **Shared arrows.** Relations of the same type that leave or reach a concept on the same side share one labeled segment that branches, if the other concepts are far enough for it. There is no switch. Relations without a type share a segment without a label, and one bent by hand stays on its own. A click on a branch selects its relation; one on the segment, or on its label, selects them all, and only then is the segment drawn as selected.
- **Connecting.** The selected concept has a dot on its top right corner. Dragging it to another concept runs `maps.connect` and selects the relation, which has no type; if that relation is already there, it is only selected. On an empty spot `maps.create-concept` creates a connected concept there, one undo step, and the cursor goes in its name. On the same concept nothing happens.
- **Boxes.** Concepts at most 28 points apart, related to the same one by the same type in the same direction, get a box around them, with one arrow for all; relations without a type count as of the same one. `boxes.js` works them out at every drawing, before the lines, so nothing is saved, and a drag opens and closes them as it goes. Each concept only has to be near another of the group.
  - **When there is none.** If it would touch another concept, there is no box, not even a smaller one. Of two boxes that would touch, or that would share a relation, the one with more concepts stays. A bent relation stays out.
  - **Several arrows** go to one box if they are for the same concepts. A box counts as one concept in a shared arrow, so a branch can end there.
  - **The box** is behind everything. A click on its empty part selects its concepts, and dragging that moves them, or all those selected if they are among them. It is never the end of a new relation: a dot dropped there creates a concept, as on an empty spot.
  - **Its arrow** is selected with any of its relations, and a click selects them all. It can't be bent, and it has a dot only at the concept, which moves them all. A branch that ends at a box has none: its other end is that of the shared arrow.
  - **The button** next to "Show everything", also with G, hides them all until pressed again or until the app closes.
- **Moving an end.** The selected relation has a dot at each end; in a shared arrow, only at that of the branch. The shared end has a dot when exactly the relations of that arrow are selected, and moves for them all. Dragging a dot to another concept runs `maps.move-end` for each, one undo step, and the relations keep their type. Nothing happens on an empty spot, on a concept at the other end of any of them, or if one of those relations already exists: all move or none does.
- **The other dots,** the one that connects and the one that bends, are there only with one record selected.
- **While a dot that connects or moves an end is dragged,** the line goes to the pointer, or to the concept it can go to, which is outlined. Relations moved together still share a segment where there is room, but join another arrow only on release. Esc gives up.
- **Bending.** The selected relation has a dot in the middle, unless it is in a shared arrow or too short to have it apart from those at the ends. Dragging it runs `maps.bend` on release, one undo step; a double click straightens the relation, which deletes its curve. Esc gives up a drag.
- **`bend`** is how far the middle is from where it would be without it, as a part of the distance between the two ends. It is measured from the curve's own `source` to its `target`, not along the relation, so inverting a relation keeps the shape and flips only the arrowhead, without writing to the curve; the current Nesso straightens it instead. If the relation moves to another concept, the curve no longer matches and is ignored. For this `source` and `target` aren't part of the key. Bending it again updates that same curve.
- **Leaving the project.** A curve points to memberships, so removing a concept from the project also removes its curves, and undo brings them back, without any code for it.
