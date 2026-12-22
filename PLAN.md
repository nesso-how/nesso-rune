# Nesso on Rune: plan

Where we want to go, and why. Current phase: **building milestone 1**.

**Next step:** the core crate, starting from the code of the maps trial.

How to read it: what is written here is decided, unless it is marked **Proposal**. The mark on a section covers all of it. When something is built, its description moves to `ARCHITECTURE.md`, which starts with the first crates, along with the reason when the choice isn't obvious. So this file gets shorter over time; past versions are in Git.

## 1. Goal

A modern, fast, customizable, and extensible learning app that covers the whole path: **source → excerpt → note → map → review**.

- It works locally and offline. The next step after that is a backend with basic authentication.
- The design is modular and made to last: a minimal core, with everything else in versioned plugins that have a manifest.
- It ships with a set of study plugins, and anyone can write their own.
- External agents connect to the local Nesso, use it as a person would, and write, test, and publish plugins with ease.
- Desktop first, mobile later.

Out of the plan for now: mobile, web, real-time collaboration, automatic layout, functions shared between plugins.

## 2. Milestones

### 1. Basic app

It answers one question: **does it make sense to continue?** So it holds only what makes it usable for real and tests the riskiest choices.

| Includes | What it tells us |
|---|---|
| Explorer with groups and projects | whether the project works as the container |
| Concepts, relations, and notes in the right panel | whether writing in Rune is pleasant |
| Map as a plugin | whether the API is enough without private access |
| Overview graph, built into the app | whether large graphs stay fast; it also shows concepts that are in no project |
| Saving to disk, undo, and redo | whether flat records hold up |
| Search by name, over concepts and projects | nothing, but real data is unusable without it |
| Import from the current Nesso | nothing, but it lets us try with real data |

**Done when** the maintainer has used it for a week on real projects. If the old Nesso is still the one they go back to, we find out why before going on.

### Later

In this order for now, each defined when its turn comes:

2. **Agents:** CLI, MCP, permissions, writing plugins.
3. **Reading:** PDF, sources, excerpts.
4. **Review.**
5. **Release:** installing external plugins, publishing, Windows and Linux, updates.
6. **Backend:** sign-in and encrypted sync.

### Technical trials

Each one opens the milestone that needs its answer. If it fails, we stop and revisit the decision behind it.

- **CLI** (2). Plugin commands run without a window, and an agent creates, tests, and fixes a plugin without help.
- **PDF** (3). Try `reader-rune-view` from `anomalyco/darkline` (MIT or Apache 2.0): a viewer that embeds in Rune, with text selection. It uses a different Rune revision from ours. Succeeds if a saved passage is found again after reopening.
- **Windows and Linux** (5). On Windows, a program with a window doesn't normally write to the terminal: check whether `nesso` needs a small second executable there. On Linux, check that commands run on a machine without a display.

## 3. Design

### Levels

| Level | Question | Contains |
|---|---|---|
| Plugin | What do you do with it? | maps, reading, review, import/export, themes, vocabularies |
| Host | Where is it saved, who connects? | storage, network, commands, plugin runtime, sync |
| Core | What is valid? | records, operations, undo, references, permissions |

- The **core** receives operations and answers with the new data or an error. It opens no files or windows, doesn't use the network, and doesn't know Rune.
- The **host** is a library that opens the storage, runs plugins and commands, and handles sync. It opens no window, but it links Rune, because the part of `rune-psychoscript` that runs scripts requires it.
- **One program**, `nesso`, sits on the host. Started without a command it opens the window, with panels, note editor, and PDF; otherwise it is the CLI, MCP included. A separate CLI would be no lighter, since running plugins requires Rune.
- The backend is not a host: it can't read the data, so it can use neither the core's rules nor plugins.

Something belongs in the core only if plugins that don't know each other must agree on what it means, or if a plugin's mistake could damage other plugins' data or security. In short: if it must hold without a screen and without a disk, it is core.

### Data

| Core data | Contents | Why in the core |
|---|---|---|
| Concept | id, name, Markdown note | The common language of plugins |
| Relation | concept → concept, with an optional relation type | Same |
| Relation type | name | Same |
| Project | name, note, group, pinned | Map, review, and reading must know what you are working on |
| Membership | project, concept | Says which concepts are in a project |
| Group | name | Organizes projects in the Explorer |
| Plugin records | fields declared by the plugin | Gives plugins their own data with the same guarantees |

All but the last mean something to Nesso; the core keeps plugin records without knowing what they mean. Concepts and relations aren't a plugin because, without a shared meaning, Nesso would be a generic database and every plugin would invent its own concepts.

**Projects**

- The project replaces the map as the container. Each project has **one map**, drawn by the Maps plugin.
- A concept can be in several projects. Its name, note, and relations are the same everywhere.
- A project is in one group or in none.
- The project says **which** concepts are there; the Maps plugin only says **where** they are and how they look. If a concept has no position yet, the plugin gives it one, unsaved because a view can't write. The first drag saves every missing position on that map in the same change, so nothing moves after a restart.
- Whether a project is pinned is data, so it syncs.
- Importing from the current Nesso happens in the host, so the core knows nothing about maps. It reads one of its backup files, the only one that holds every map with its layout and groups, and never touches its data. Each map becomes a project with its positions, colors, and curves; map groups become project groups; concepts, relations, and notes are kept and shared between projects. A concept on no map stays in the graph only. An import always adds and never replaces or updates, so importing twice makes two copies, and the dialog says so beforehand: updating would mean choosing who wins when both apps changed a concept, too much for something done once or twice. There is no way back: changes made in one app don't reach the other.

**Flat records**

Every piece of data, from the core or a plugin, has the same shape: `id`, `type`, and a few simple fields. A field is text, number, yes/no, date, or a reference `{"@id": "…"}`. No lists or nested objects: a list becomes several records.

Always write "record type" in full: **relation types**, such as "causes", are content chosen by the person studying. The import brings theirs, and typing a new name in a relation's type field creates one. A type no relation uses is hidden from the list, not deleted: with sync, another device could be creating a relation with it, which would then be lost. Typing its name again brings it back. Deleting a type is still a valid operation, for example for an agent, but the core refuses it when it would leave two identical relations without a type, and says which ones to change.

A relation's type is optional: a new arrow has no label until it gets a name, and clearing the name removes the type. The current Nesso does this with a hidden default type; the import turns that one into no type.

**References**

- **Required reference:** if its target disappears, so does the record. **Optional:** the field is cleared. All in the same change, so one undo brings everything back.
- Records stay when their plugin is uninstalled, and are there again if it is reinstalled.

| Action | Effect |
|---|---|
| Remove a concept from a project | its membership goes, and with it everything plugins attached to that membership, such as its place on the map; the concept stays in the graph |
| Delete a concept | its relations and all its memberships go too |
| Delete a project | its memberships go, and with them everything plugins attached to them; relations stay between the concepts that stay |
| Delete a group | its projects stay, without a group |

The core doesn't know what a place on the map is: it only follows references.

The interface combines these actions so that concepts created by mistake don't pile up in the graph:

- **Delete key in a project**, as today: a concept that is also in another project only leaves this one; a concept that is nowhere else is deleted.
- **"…" menu of a concept**: "Remove from project" always keeps it in the graph. "Delete concept" deletes it everywhere, and asks first if it is in other projects.
- **Deleting a project**, as today: the dialog says that concepts found only there go too, with a checkbox to keep them.

**Keys**

- A type can declare which fields identify it, such as project + concept for membership. The id derives from them, so two devices that add the same concept to the same project offline end up with one membership.
- Key fields never change. What can change has its own permanent id: changing a relation's type is a normal `update`, and its curve on the map stays attached. The core refuses two identical relations; how to merge two created on separate devices is decided with sync.

**Saving**

One SQLite database, through `rusqlite` with SQLite bundled, as OpenCode does on Rune: read from memory, written in the background.

- One table with a row per record: id, type, version, and fields as JSON. Plugin records are in it too, so a new plugin doesn't change the table.
- Every change is saved right away, with no "Save" button, and each batch is written in full or not at all. A crash can lose the changes still waiting to be written, normally only the last one, but never leaves half of one. If the disk fails, the app says so.
- Settings, from the trial: a write-ahead log with `synchronous=FULL` and `fullfsync` on, because on macOS a plain `fsync` can lose or reorder writes in a power loss, and an exclusive lock, because without it a disk that disappears can crash the app instead of returning an error. Batches waiting to be written share one transaction, so a queue empties quickly.
- The document has **one owner at a time**, which the lock enforces: if the window is open, the CLI talks to it and changes show immediately; otherwise the CLI opens the storage directly. No always-on service.
- `rusqlite` is used without its default features: they bring a dependency whose license `deny.toml` doesn't allow.
- Undo lasts while the app is open and starts empty after a restart.
- Writing a note has two levels of undo, as today. While the cursor is in it, undo takes back a bit of text at a time and is the editor's own. Outside, everything written from entering the note to leaving it is one step. The text is still saved as it is written, so the core must let a change join the last undo step.
- One backup a day, keeping the last seven.
- The data folder is `nesso-rune`: the current Nesso already uses `nesso`.

**What is not data**

The open project, selection, open note, zoom, and panels are **app state**: they stay out of undo and sync, and change through commands.

### Operations

Data changes only through `create`, `update`, and `delete`, in the same shape for app, plugins, agents, and sync.

```js
nesso.apply([
  { create: "concept", id, fields: { label: "Memory" } },
  { update: id, fields: { notes: "…" } },
  { delete: id },
])
```

- A batch passes in full or not at all, and is undone together.
- Every operation has an author: person, plugin, or agent. The host adds it, so nobody can claim to be someone else.
- Only the given fields change, so changes to different fields merge.
- During a drag, the preview stays in the plugin: it writes once, on release.

### Commands

Everything a person can do in the app is also a command, so it works the same from the interface, the CLI, and MCP.

Core and plugin commands have the same shape:

- An id that starts with its owner, such as `concept.create` or `review.due`, and a readable name.
- Declared parameters, with the same types as record fields.
- A JSON result, or an error that says how to fix the problem.
- One undo entry with the command's name, even if it makes many changes or runs other commands.

Rules:

- A command never asks for confirmation; the interface does, before running it. An agent with the permission can delete without confirming, and undo covers mistakes. Which permissions agents get is decided in milestone 2.
- A command that needs the window, such as selecting a concept or opening a note, declares it and returns a clear error without one. All others work without a window.
- Continuous gestures aren't commands: dragging a node runs one command, on release.

### Plugins

Bundled plugins use the same API as everyone else's, with no private access. What they lack is added to the API for all plugins. Example: a map needs the width of a text, so every plugin can measure one.

Each plugin's details are decided when that plugin is designed.

**API**

The code exports what the manifest declares, with the same ids. It registers nothing:

```js
const nesso = require("nesso");

module.exports = {
  commands: { due: (ctx, params) => … },
  views:    { review: (view, ctx) => … },
  sections: { schedule: (view, ctx) => … },
};
```

`ctx` gives the open project and the selection, always a list, even for one record. `view` is Rune's own argument, which also says whether the theme is dark. Four functions are enough to act:

| | What it does |
|---|---|
| `get(id)` | reads one record |
| `list(type, filter)` | reads many |
| `apply(operations)` | writes |
| `run(command, params)` | runs a Nesso or plugin command, such as selecting or opening a note |

- A view **describes** what to show; the app draws it and decides when to call it again: when a record type it reads changes, when `ctx` changes, or after one of its events, such as a click. Hidden views aren't recomputed. There is no `watch`.
- View state, such as the current card of a review, stays in the plugin. For an animation the plugin uses a timer, which also causes a redraw.
- Commands and calculations work without a window, apart from views and sections. This makes a plugin testable and usable from the CLI.
- Layout uses `@rune/ui` as it is; controls such as buttons come from Nesso's components (see "Components").
- To draw, a view also has `ui.scene`, a canvas with zoom, layers of shapes and text, and areas that react to clicks and drags, and `nesso.measure(text, style)`, which gives a text's width. The maps trial needed both. Their shape can change until milestone 2, when others start writing plugins.
- Files, images, notifications, and network are capabilities to declare, added when a plugin really uses them.
- Errors have a stable code and say how to fix the problem: agents read them too.
- No API for device state, such as zoom, until a plugin needs to keep it. So at first a map opens showing everything after a restart, not where it was left; to revisit if it annoys during the trial week.
- The overview graph, with every concept, is part of the app, not a plugin, for performance. It behaves as in the current Nesso: **Graph** in the Explorer opens it, a click highlights the neighbors and shows the note, and a double click opens the project that contains the concept. With nothing selected, the right panel shows a short hint. Names and notes can be edited there, but creating a concept needs an open project.

**Dependencies**

Plugins depend on each other's record types, never on each other's code. At first they share only data.

- Each record type has one owner, the only one who changes and migrates it. Other plugins can at most read it.
- A dependency can be optional: without it, the plugin works with fewer features.
- If a required one is missing, Nesso doesn't enable the plugin and says what to install.

Built when a plugin first reads another's data, probably with Reading and Review. Until then it stays open what happens to a plugin when the owner changes the format of the data it reads.

**Manifest and permissions**

An npm package with the manifest in the `nesso` field of `package.json`, as today: a single file, readable without running code.

```json
{
  "name": "nesso-plugin-review",
  "version": "1.2.0",
  "keywords": ["nesso-plugin"],
  "nesso": {
    "id": "review",
    "api": "1.0",
    "entry": "init.js",
    "types": {
      "answer": {
        "version": 1,
        "fields": { "concept": { "ref": "concept" }, "at": "date", "rating": "number" }
      }
    },
    "uses": { "reading.excerpt": { "version": 1, "optional": true } },
    "read": ["concept", "relation", "project", "membership"],
    "write": [],
    "commands": [{ "id": "due", "label": { "en": "Concepts to review" }, "params": { "project": { "ref": "project" } } }],
    "views": [{ "id": "review", "label": { "en": "Review" } }],
    "sections": [{ "id": "schedule", "for": "concept", "label": { "en": "Review" } }]
  }
}
```

- The core checks the declared fields, and TypeScript types are generated from them.
- The manifest uses short names for what the plugin owns, and Nesso adds the plugin's id: `answer` becomes `review.answer`. So a plugin can't declare anything in another's name. Everywhere else, names are always full.
- The id never changes after publishing, because it ends up in saved data. Two plugins with the same id can't be installed together.
- Permissions are the record types in `read` and `write`, not single changes: whoever can rename a concept can also delete it. A plugin can always write its own types; at first it can only read those of other plugins.
- Permissions also hold for the commands a plugin runs: `run` can't change a record type the plugin couldn't change with `apply`. What a deletion takes with it through references is always allowed, whatever its type.

**Maps records**

| Record type | Fields |
|---|---|
| node: how a concept appears on a project's map | `membership`, `x`, `y`; optional `color`, `bold`, `italic`, `strikethrough` |
| curve: how far a relation is bent by hand | `project`, `relation`, `source` and `target` (the memberships of its two concepts), `bend` |

- One node per membership, and one curve per relation in each project: those references are their keys. A curve's `source` and `target` are not part of its key, because a relation can be inverted or moved to another concept.
- **Shared arrows:** relations of the same type that leave or reach the same concept on the same side share one labeled segment that branches, as today. The map works this out while drawing: nothing is stored, and there is no switch. Clicking the segment selects them all; clicking a branch selects that relation. Relations without a type share a segment without a label, and a relation bent by hand stays on its own.
- A curve also points to memberships, so removing a concept from the project removes its curves too, and undo brings them back, without any code for it.
- `bend` is measured from the curve's own `source` to its `target`, not along the relation. So inverting a relation keeps the shape and flips only the arrowhead, without writing to the curve; the current Nesso straightens it instead.
- If a relation moves to another concept, its curve no longer matches and is ignored: the arrow goes back to automatic, as today. Bending it again updates the same record.
- A map of 200 concepts must stay smooth while dragging, under 16.7 ms a frame in a release build; the trial took about 10 on an M4 Pro. Larger maps work, but aren't worth more code: 500 concepts took about 25.

**Examples of other plugin records**

**Proposal.** Decided when each plugin is designed.

| Plugin | Record type | Contents |
|---|---|---|
| Reading | source: the material you study, such as a PDF or a web page | title, address or file |
| Reading | project source | source, project |
| Reading | excerpt: a passage you highlight in a source | source, text, location in the source |
| Review | answer | concept, date, rating |

**Publishing**

A normal `npm publish` from the author's account, with no registry or package manager of our own. **Proposal:** Nesso finds plugins on npm through the `nesso-plugin` keyword, as today.

### Interface

The Explorer on the left and the navbar stay as in the current Nesso. The Explorer has two levels, group → project: no nested folders and no files. Neither is extensible, apart from view tabs and menu commands. A plugin extends the window in two places:

- **View:** fills the central content, with a tab in the navbar. The map is a view too. A view's controls live in the view.
- **Section:** a block in the right panel. The app's sections come first. Plugin sections can be collapsed from the start; reordering and hiding them arrive when there are at least two.

The right panel shows the details of what is selected, whichever view is open. No plugin takes over the whole panel. With no selection, the subject is the open project.

A section declares which record type it appears for (`for`) and, if needed, only in which view (`view`). If a section breaks, it shows the error in its own space and the rest keeps working. For example:

| Selection | App sections | Plugin sections |
|---|---|---|
| Concept | name, note, connections, projects | Maps: color and style, only in the map view. Review: next date. Reading: linked excerpts |
| Relation | type, concepts it connects, direction, and the other projects it appears in, since changes apply there too | |
| Excerpt | | Reading: text, source, create concept |
| Nothing | project name and note | Reading: project sources |

Each "…" menu acts on what it sits next to:

| Menu | Acts on | Contains |
|---|---|---|
| Explorer row | that project | rename, pin, move to group, delete, as today |
| Navbar | the open project | plugin commands only, as today |
| Top of the right panel | the selected concept or relation | remove from project, delete concept; delete relation |

- A pinned project also appears in its group; when open, only the row in the group is highlighted.
- The right panel can shrink to 200 px, as today, and every section has to fit. So Maps shows the color as one swatch that opens the presets and a custom color, not as a row of presets.
- Search results and the connections list show no colors: a color belongs to a concept on one project's map, and to the Maps plugin.

**Selection**

A **project is opened**; everything else **is selected**. There is one selection for the whole window: views read and change it, so plugins work together without knowing each other.

- **What:** concepts, relations, and the records a plugin makes selectable, such as an excerpt or a source. Not groups, nor internal records such as nodes and answers.
- **How:** a click in a view, a search result, a link in the right panel, or a command.
- **Back to the project:** Esc, a click on empty space, or a click on the project name at the top of the panel, which is needed in views with no empty space, such as the PDF.
- **Switching view** keeps it; **switching project** clears it, except from the projects listed in the panel, which keep the selected concepts.
- **Several records at once:** the panel shows the count and only the sections that declare they handle more than one, such as color.
  - Concepts: their names, where clicking one selects only that one, and their projects, with how many of them each contains. Opening one of those projects keeps selected the concepts it contains. Color and style apply to all of them.
  - Relations of the same type: renamed and inverted together.
  - Concepts and relations together: only the counts and the "…" menu to delete them.
- Selecting doesn't move the view: "show on map" is a separate command.
- Text highlighted with the cursor is not a selection: the excerpt is, once created.

**First launch**

- With no data, the window offers only two choices, new project and import from the current Nesso. The navbar and the right panel appear once there is something to show.
- A new project opens on its empty map with the cursor in the name field, and reads "Untitled" until it has a name.
- **Import:** Nesso finds the latest backup by itself and shows its date and contents before importing; another file can be chosen. The dialog says that the current Nesso stays as it is and that later changes there won't arrive. Then the graph opens, with a notification to undo the whole import. Once there is data, the import is still found by typing "import" in the search, the only command listed there for now.
- **No guided introduction:** one short hint appears on the map when it helps, such as how to add the first concept, or how to connect two once they exist. The current Nesso has a four-step introduction with an example graph; hints are less to build and leave no example to delete.

### Components

A `crates/ui` crate holds everything that gives Nesso its look. It is not a port of `@nesso-how/ui`: Rune Kit already has buttons, menus, dialogs, fields, tabs, toasts, and split panels. The crate adds:

- **Nesso's look**, light and dark: the current app's colors, borders, and spacing. We start from Rune Kit's components and adapt them, first through its theme values, and with our own code only where those aren't enough.
- **The components we use**, re-exported from Rune Kit, plus the few it lacks. They arrive when a screen needs them, not all at once.
- **The same components for plugins**, as `ui.button` and so on: `@rune/ui` has only boxes and text, so each plugin would otherwise draw its own button.
- **A gallery** with a scene per component, in every state, light and dark. It is a native development program, not part of the app; `--snap` saves each scene as an image for agents. A web version can come later, as a catalog for plugin authors.

It doesn't know the core or the host: it receives values and reports events. The app connects it to the data and gives its components to the plugin runtime.

| Rule | Checked by |
|---|---|
| The app takes controls only from `crates/ui` | the compiler: the app doesn't declare `rune-kit` |
| Colors come only from the theme | `clippy.toml` in `crates/app` forbids building colors; `nesso plugin check` does the same for plugins |
| The app doesn't build its own controls | `clippy.toml` in `crates/app` forbids making a box clickable or styling its hover and press; to try when the crates exist. For plugins, which need clicks and drags, `nesso plugin check` only warns |
| Every component has a gallery scene | a test |
| One component per purpose; differences are named variants, not free styling | review |
| What appears in two places moves to `crates/ui` | review |

Milestone 1 needs these. "Rune Kit" means the component exists there, not that it already fits.

| Where | Component | Starts from |
|---|---|---|
| Everywhere | button, icon button, tooltip, divider | Rune Kit |
| Window | resizable panels, scroll area | Rune Kit |
| | panel header, with one fixed height so the content below never shifts | ours |
| Explorer | tree with inline rename, context menu | Rune Kit |
| Right panel | text field, searchable choice, collapsible section, color picker | Rune Kit |
| | note editor | Rune Kit's `TextArea`, with the Markdown styling tried in the spike |
| Map | toolbar | Rune Kit |
| Search | dialog with a field and a list of results | Rune Kit's dialog and field, and its `search` for matching, which already handles accents |
| Messages | confirmation dialog, notification with "Undo" | Rune Kit |
| | empty state | ours |

Tabs, tables, switches, and settings wait for a screen that needs them.

### Agents

- The **CLI** is the main entry point: JSON output, composable, natural for plugin authors. **MCP** is a thin adapter (`nesso mcp`) for clients without a terminal, such as Claude Desktop and ChatGPT.
- An agent receives **permissions** on first connection, which can be revoked. Within them it edits without confirmation; every change carries its name and can be undone.
- Installing a plugin, widening permissions, and publishing always need a person's confirmation.
- Limit: a program running under the user's account can still read Nesso's files. Permissions prevent mistakes and abuse through Nesso, not a hostile program.

**Proposal:**

- Agent permissions follow the same model as plugins: record types to read and write, with ready-made levels such as "read" and "read and edit".
- Types, manifest schema, and documentation are generated from a single API definition, so they can't drift apart.
- Commands for writing a plugin:

| Command | What it does |
|---|---|
| `nesso plugin spec` | prints the current API, for people and agents |
| `nesso plugin new` | creates a plugin that works and passes its tests |
| `nesso plugin dev` | loads it in the app and reloads it on every save |
| `nesso plugin test` | runs it without a window on sample data |
| `nesso plugin snap` | image and structure of its view |
| `nesso plugin check` | checks the package before publishing |

### Backend

The server receives **encrypted** data and can't read it. Search and plugins always run on the device. Losing every device requires a **recovery key**.

**Proposal:**

- The server starts as transport: authentication, devices, and exchange of operations. It shares only the message format; the device that receives the changes applies the rules and merges them, so offline always works.
- Sign-in and key are separate: recovering the account isn't enough to recover the data. That takes another connected device or a recovery key.
- The server still sees accounts, devices, times, and sizes.
- A future web version will have to decrypt in the browser.

### Compatibility

App, plugin API, record type, and file format versions are independent.

Five contracts can't change freely after release, and the other parts rest on them. Before release they can, with one exception: once the trial week of milestone 1 starts, every format change converts the data already written.

| Contract | Used by | Version |
|---|---|---|
| Data | everyone | one per record type |
| Operations | app, plugins, CLI, MCP, sync | with the format |
| Commands | palette, CLI, MCP | with the API |
| Plugin API and manifest | plugins | `major.minor`, as today |
| JSON-LD format | import, export, backup | its own, with migrations |

Declare the plugin API 1.0 only when Maps, Reading, and Review all work on it.

## 4. Repo

```
crates/core          data, operations, permissions
crates/host          storage, commands, plugins, sync
crates/ui            theme, components, and their gallery
crates/app           the `nesso` program: window, CLI, and MCP
plugins/             bundled plugins
fixtures/            sample documents for tests
scripts/             checks
spike/               first trial of Rune, deleted once the new app replaces it
```

Storage, plugins, and sync start as modules of the host and become crates only if needed. The whole repo is in English, with one `AGENTS.md` in the root. References: `anomalyco/rune`, and OpenCode Rune in `anomalyco/opencode` under `packages/desktop`.

### Tests

An image can't show a lost record, and a test can't say whether a view looks right. So:

- **Data, permissions, sync, and migrations:** automated tests.
- **Rules that must always hold:** property tests with `proptest`, a test-only dependency, from the core's first operations. Random sequences check that the document stays valid; undo and redo restore it exactly; a rejected batch changes nothing; export and import give back the same data; two devices that receive the same changes end up equal.
- **Interface:** Rune's `--snap`, `--tree`, and `--script`, inspected by a person or an agent.
- **Gestures that change data**, such as dragging a concept or cancelling with Esc: a few tests with Rune's `App::headless_runtime`.

To be reviewed during development if it proves unsustainable.

### Still to add

`scripts/check.sh` runs every check, the same locally and in CI. Prefer configuration of existing tools over scripts of our own.

| What | When |
|---|---|
| `cargo-deny` bans Rune in the core | in the change that creates the crates, which isn't done without it |
| `clippy.toml` in `crates/core` forbids files, network, and clock | same |
| `unwrap()` denied outside tests | same |
| CI runs clippy and tests on the new crates. Today `scripts/check.sh` skips both there, because the only crate is the macOS spike | same |
| `nesso plugin check` on bundled plugins | with the CLI |
| `cargo-fallow`, first as a report: unused public code, duplication, complexity. If it isn't reliable, `cargo-shear` for unused dependencies | at the end of milestone 1 |
| First run of the PR title check | with the first PR |
| `app`, a skill that opens the app or the gallery for a look | with the first crates |
| A skill for writing plugins, for our agents and external ones. Other topics become skills, loaded only when needed, instead of making `AGENTS.md` longer | milestone 2 |
| Visual comparison: an agent compares the gallery's `--snap` images before and after a change, as Isocast does in `anomalyco/isocast` | when the gallery exists |
| `retro`, a skill that looks at past sessions for repeated corrections | when there are enough sessions to learn from |
| `SECURITY.md` | before giving the app to anyone |
| `CHANGELOG.md`, the release process, and a `release` skill | with the first published version |

## 5. Postponed and risks

### Postponed

- **Boxes around grouped concepts** on the map, which the current Nesso draws for nearby concepts sharing a relation.
- **Ready-made vocabularies**, sets of relation types that come as plugins.
- **Search inside notes.**
- **Guided introduction:** only if people get stuck with the hints alone.
- **Heavy views:** a large view is recomputed on every change. When a real one slows down, use Rune's `view.Memo`, similar to React's `useMemo`.
- **Review plugin:** what gets reviewed, only concepts or also relations and excerpts.
- **Reading plugin:** highlighting creates an excerpt, which becomes a concept when you rewrite it in your own words. Agreed direction, to pick up when the plugin is designed. Sources and excerpts open inside the project and don't appear in the Explorer.
- **Fixed content in the right panel**, such as a timer or a chat: only if a real plugin needs it.
- **Functions shared between plugins:** when a real case needs them. OpenCode Rune already has a similar model (`Contracts`).

### Risks

- Rune is at 0.0.1, with no releases and a changing API.
- Flat records: a map of 500 concepts means 500 more records.
- PsychoScript is young: its limits and performance are known only for the two plugins tried.
- Plugin record types are public contracts: an incompatible change breaks whoever uses them.
- Nesso's current plugins (React) must be rewritten.
