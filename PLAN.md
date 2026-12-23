# Nesso on Rune: plan

Where we want to go, and why. Current phase: **building milestone 1**.

How to read it: what is written here is decided, unless it is marked **Proposal**. The mark on a section covers all of it. When something is built, its description moves to [ARCHITECTURE.md](ARCHITECTURE.md), along with the reason when the choice isn't obvious. So this file gets shorter over time; past versions are in Git.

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

**Order**, for what is left: the rest of the window, the map, the overview graph and the import, then the trial week.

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
- **Windows and Linux** (5). On Windows, a program with a window doesn't normally write to the terminal: check whether `nesso` needs a small second executable there. The storage locks the data folder, and waits until it is on disk, by opening it as a file: Windows normally refuses, so the document probably won't open there until that is changed. New ids also rest on weaker random sources there: check whether they are enough. On Linux, check that commands run on a machine without a display. There other users may also be able to read the data folder, which on macOS they can't: create it readable only by its owner. On Linux Rune has no native menus, so right-clicking in a note opens nothing until we show its menu with ours, through `Menu::from_popup_menu`.

## 3. Design

### Levels

| Level | Question | Contains |
|---|---|---|
| Plugin | What do you do with it? | maps, reading, review, import/export, themes, vocabularies |
| Host | Where is it saved, who connects? | storage, network, commands, plugin runtime, sync |
| Core | What is valid? | records, operations, undo, references, permissions |

- The **host** opens no window, but it links Rune, because the part of `rune-psychoscript` that runs scripts requires it.
- **One program**, `nesso`, sits on the host. Started without a command it opens the window, with panels, note editor, and PDF; otherwise it is the CLI, MCP included. A separate CLI would be no lighter, since running plugins requires Rune.
- The backend is not a host: it can't read the data, so it can use neither the core's rules nor plugins.

### Data

**Projects**

- Whether a project is pinned is data, so it syncs.
- The import will also bring positions, colors, and curves, in the same step. Its command, for the CLI and agents, comes with the CLI, on top of the same two functions the window uses.

**Relation types**

Always write "record type" in full: **relation types**, such as "causes", are content chosen by the person studying. How to merge two identical relations created on separate devices is decided with sync.

A new arrow has no label until it gets a name. The current Nesso does this with a hidden default type.

**Saving**

Still to build, each with the part that needs it:

- **When a plugin brings a new version of its type**, the document opens as it is, and the records are converted when the plugin is enabled. If that fails, they stay as they were and only that plugin isn't enabled, which is what happens today whenever there are records.
- **A lasting history** is designed with agents and sync. Until then the author of a change is only on its undo step, and who made the earlier changes won't be known.
- **One owner at a time:** if the window is open, the CLI talks to it and changes show immediately; otherwise the CLI opens the storage directly. No always-on service.

**What is not data**

The open project, selection, open note, zoom, and panels are **app state**: they stay out of undo and sync, and change through commands.

### Commands

Still to build:

- **Creating a concept already related to another one** comes with the connections of the map, which has to save its position in the same step.
- **A command that needs the window**, such as selecting a concept or opening a note, declares it and returns a clear error without one. All others work without a window.

The interface shows "Rename" and "Pin", though both run `project.update`. Which permissions agents get is decided in milestone 2, and with them whether an agent can run the commands of plugins: until then only a person can.

### Plugins

Bundled plugins use the same API as everyone else's, with no private access. What they lack is added to the API for all plugins.

Each plugin's details are decided when that plugin is designed. The API can change until others start writing plugins, when this app replaces the current Nesso.

**API**

Sections are exported like views, with the ids the manifest declares, and work in the same way:

```js
module.exports = {
  sections: { schedule: (view, ctx) => … },
};
```

Agents and sync will write operations in the same shape as `apply`.

- There is no `watch`.
- View state, such as the current card of a review, stays in the plugin. For an animation the plugin uses a timer, which also causes a redraw.
- Layout uses `@rune/ui` as it is; controls such as buttons come from Nesso's components (see "Components").
- `ui.scene` still needs lines, for the arrows of the map.
- **Views follow what they read.** `get` and `list` take the fields the plugin needs, such as `nesso.get(id, ["name"])`; without them they give the whole record, as now. While a view is drawn Nesso remembers what it read, and draws it again only when that changes, not when anything of a type its plugin may read does.
  - Why: with 200 concepts and 300 relations on the map, a letter in a note takes about 13 ms on an M4 Pro, close to the 16.7 of a smooth window, because the note is part of the concept and the whole map is drawn again. A drag also hands every note to the plugin at every frame.
  - Nothing to declare, so nothing to forget: a view can't use a field it didn't ask for, and one that asks for everything is only slower. The records found count too: a `list` changes when one is created or deleted, and a `get` that found nothing when that record appears.
  - The core counts changes by field, not only by type. Built right after the relations are drawn, in a PR of its own.
- The rows of a `ui.virtualList` can't read the document yet. The first plugin with a long list adds it, with the `around_read` of `rune-psychoscript`.
- Files, images, notifications, and network are capabilities to declare, added when a plugin really uses them.
- No API for device state, such as zoom, until a plugin needs to keep it. To revisit if it annoys, during the trial week, that a map always opens showing everything.
- The overview graph, with every concept, is part of the app, not a plugin, for performance. It behaves as in the current Nesso: **Graph** in the Explorer opens it, a click highlights the neighbors and shows the note, and a double click opens the project that contains the concept. With nothing selected, the right panel shows a short hint. Names and notes can be edited there, but creating a concept needs an open project.

**Dependencies**

Plugins depend on each other's record types, never on each other's code. At first they share only data.

- Each record type has one owner, the only one who changes and migrates it. Other plugins can at most read it; today they can't.
- A dependency can be optional: without it, the plugin works with fewer features.
- If a required one is missing, Nesso doesn't enable the plugin and says what to install.

Built when a plugin first reads another's data, probably with Reading and Review. Until then it stays open what happens to a plugin when the owner changes the format of the data it reads.

**Manifest**

Still to add to the one in `ARCHITECTURE.md`; until they work, declaring them is an error:

```json
"uses": { "reading.excerpt": { "version": 1, "optional": true } },
"sections": { "schedule": { "for": "concept", "label": "Review" } }
```

- TypeScript types are generated from the declared fields, which the core checks.
- The id never changes after publishing, because it ends up in saved data.

**Relations on the map**

The record types are in `ARCHITECTURE.md`; still to build is what draws and changes the relations.

- A curve's `source` and `target` are not part of its key, because a relation can be inverted or moved to another concept.
- **Shared arrows:** relations of the same type that leave or reach the same concept on the same side share one labeled segment that branches, as today. The map works this out while drawing: nothing is stored, and there is no switch. Clicking the segment selects them all, once several can be selected; clicking a branch selects that relation. Relations without a type share a segment without a label, and a relation bent by hand stays on its own.
- **Creating a connection** happens here, not in the right panel, which is for moving around. A concept from another project, or a new one, joins the open project in the same undo step, and the map puts it near the one it is connected to.
  - With the mouse, as today: a drag from a concept's handle to another concept, or to an empty spot, which creates a concept there and starts naming it.
  - With "Connect to…", also in the concept's menu and with Cmd+L: a search like that of "Add to project", with the concepts of the open project first, then the others, and last "Create" with the name typed. It then selects the relation, so the panel can change its type or invert it. It is the only way to reach a concept of another project, which the map doesn't show.
- **Moving an end:** the selected relation has a dot at each end. Dragging one to another concept moves that end there, in one undo step, and the relation keeps its type. As today, nothing happens on an empty spot, on the concept at the other end, or if that relation already exists. In a shared arrow only the end on the branch can be moved; the shared one moves with all its relations, once several can be selected.
- A curve also points to memberships, so removing a concept from the project removes its curves too, and undo brings them back, without any code for it.
- `bend` is measured from the curve's own `source` to its `target`, not along the relation. So inverting a relation keeps the shape and flips only the arrowhead, without writing to the curve; the current Nesso straightens it instead.
- If a relation moves to another concept, its curve no longer matches and is ignored: the arrow goes back to automatic, as today. Bending it again updates the same record.
- A concept without a place that is related to one that has it goes near that one, however it joined the project. The map can't tell how, and it is a better place than the grid.
- Built in two PRs: first drawing, selecting, and bending relations, with the shared arrows, then creating connections and moving their ends.
- A map of 200 concepts must stay smooth while dragging, under 16.7 ms a frame in a release build, also with its relations; the trial took about 10 on an M4 Pro. Larger maps work, but aren't worth more code: 500 concepts took about 25.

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

The navbar stays as in the current Nesso. Neither it nor the Explorer is extensible, apart from view tabs and menu commands. A plugin extends the window in two places:

- **View:** fills the central content. Still to build is a tab for each in the navbar, once there are two. A view's controls live in the view.
- **Section:** a block in the right panel. The app's sections come first. Plugin sections can be collapsed from the start; reordering and hiding them arrive when there are at least two.

The right panel shows the details of what is selected, whichever view is open. No plugin takes over the whole panel.

The app sections in this table are those still to build. A section declares which record type it appears for (`for`) and, if needed, only in which view (`view`). If a section breaks, it shows the error in its own space and the rest keeps working. For example:

| Selection | App sections | Plugin sections |
|---|---|---|
| Concept | | Maps: color and style, only in the map view. Review: next date. Reading: linked excerpts |
| Excerpt | | Reading: text, source, create concept |
| Nothing | | Reading: project sources |

Each "…" menu acts on what it sits next to:

| Menu | Acts on | Contains |
|---|---|---|
| Navbar | the open project | plugin commands only, as today |

- The right panel can shrink to 200 px, as today, and every section has to fit. So Maps shows the color as one swatch that opens the presets and a custom color, not as a row of presets.

**Selection**

Today it is one concept or one relation; still to build:

- **What:** also the records a plugin makes selectable, such as an excerpt or a source. Not groups, nor internal records such as nodes and answers.
- **How:** also a command.
- **Switching view** keeps it.
- **Several records at once:** the panel shows the count and only the sections that declare they handle more than one, such as color.
  - Concepts: their names, where clicking one selects only that one, and their projects, with how many of them each contains. Opening one of those projects keeps selected the concepts it contains. Color and style apply to all of them.
  - Relations of the same type: renamed and inverted together.
  - Concepts and relations together: only the counts and the "…" menu to delete them.
- Selecting doesn't move the view: "show on map" is a separate command.
- Text highlighted with the cursor is not a selection: the excerpt is, once created.

**First launch**

- With no data, the window offers import from the current Nesso next to "New project". The navbar appears once there is something to show.
- **Import:** Nesso finds the latest backup by itself and shows its date and contents before importing; another file can be chosen. The dialog says that the current Nesso stays as it is, that later changes there won't arrive, that importing again adds a second copy, and what is left out. Then the graph opens, with a notification to undo the whole import. Once there is data, the import is still found by typing "import" in the search, the only command listed there for now.
- **No guided introduction:** one short hint appears on the map when it helps. The one for the first concept is there; still to build is how to connect two once they exist. The current Nesso has a four-step introduction with an example graph; hints are less to build and leave no example to delete.

### Components

Still to build:

- **The other components we use**, re-exported from Rune Kit, plus the few it lacks. They arrive when a screen needs them. We adapt them first through the theme, and with our own code only where that isn't enough.
- **The same components for plugins**, as `ui.button` and so on: `@rune/ui` has only boxes and text, so each plugin would otherwise draw its own button.
- **A web gallery**, perhaps, as a catalog for plugin authors.

| Rule | Checked by |
|---|---|
| Plugins take colors only from the theme | `nesso plugin check` |
| Plugins don't build their own controls | `nesso plugin check` only warns, since plugins need clicks and drags |
| One component per purpose; differences are named variants, not free styling | review |
| What appears in two places moves to `crates/ui` | review |

Milestone 1 still needs these. "Rune Kit" means the component exists there, not that it already fits.

| Where | Component | Starts from |
|---|---|---|
| Right panel | color picker, with the map | Rune Kit |
| Map | toolbar | Rune Kit |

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

The server receives **encrypted** data and can't read it. The declarations of plugin record types are synced with their records. Search and plugins always run on the device. Losing every device requires a **recovery key**.

**Proposal:**

- The server starts as transport: authentication, devices, and exchange of operations. It shares only the message format; the device that receives the changes applies the rules and merges them, so offline always works.
- Sign-in and key are separate: recovering the account isn't enough to recover the data. That takes another connected device or a recovery key.
- The server still sees accounts, devices, times, and sizes.
- A future web version will have to decrypt in the browser.

### Compatibility

Five contracts can't change freely once something rests on them. Data, operations, and the JSON-LD format: from the trial week of milestone 1, when every format change converts the data already written. Commands, and the plugin API with its manifest: from when this app replaces the current Nesso.

| Contract | Used by | Version |
|---|---|---|
| Data | everyone | one per record type |
| Operations | app, plugins, CLI, MCP, sync | with the format |
| Commands | palette, CLI, MCP | with the API |
| Plugin API and manifest | plugins | `major.minor`, as today |
| JSON-LD format | import, export, backup | its own, with migrations |

Declare the plugin API 1.0 only when Maps, Reading, and Review all work on it.

## 4. Repo

Still to add:

```
fixtures/            sample documents for tests
```

Storage, plugins, and sync start as modules of the host and become crates only if needed. There is one `AGENTS.md`, in the root. References: `anomalyco/rune`, and OpenCode Rune in `anomalyco/opencode` under `packages/desktop`.

### Tests

An image can't show a lost record, and a test can't say whether a view looks right: hence the rules in `AGENTS.md`. Still to come:

- **Property tests**, as the core and the storage have: export and import give back the same data; two devices that receive the same changes end up equal.

To be reviewed during development if it proves unsustainable.

### Still to add

Prefer configuration of existing tools over scripts of our own.

| What | When |
|---|---|
| `cargo-fallow`, run once by hand for unused public code and duplication. The first try, in #15, said little because the app didn't use most of that code yet. It joins `scripts/check.sh` only if it finds real problems with few false alarms | in the first simplification after the map |
| `nesso plugin check` on bundled plugins | with the CLI |
| An app to install, made on the maintainer's Mac with `rune bundle`, not signed by Apple. Not tried yet | for the trial week |
| A release workflow for macOS, started by a `v*` tag: `rune bundle` signs the app and has Apple approve it. Updates wait for milestone 5 | after the trial week, if we go on |
| A skill for writing plugins, for our agents and external ones. Other topics become skills, loaded only when needed, instead of making `AGENTS.md` longer | milestone 2 |
| `retro`, a skill that looks at past sessions for repeated corrections | when there are enough sessions to learn from |
| `SECURITY.md` | before giving the app to anyone |
| `CHANGELOG.md`, the release process, and a `release` skill | with the release workflow |

## 5. Postponed and risks

### Postponed

- **Boxes around grouped concepts** on the map, which the current Nesso draws for nearby concepts sharing a relation.
- **Ready-made vocabularies**, sets of relation types that come as plugins.
- **Search inside notes.**
- **A row of formatting buttons above the note**, and **pasting from the web with its formatting**. At first the note editor has only Markdown and shortcuts, and pastes plain text.
- **Images, tables, formulas, and code blocks in notes.** They show as they are written, as in the current Nesso.
- **Guided introduction:** only if people get stuck with the hints alone.
- **Heavy views:** when a real one is still slow after "Views follow what they read" (see "Plugins"), use Rune's `view.Memo`, similar to React's `useMemo`. To check during the trial week, on real maps and on a slower computer.
- **Review plugin:** what gets reviewed, only concepts or also relations and excerpts. Also whether to bring over the review data of the current Nesso, which the import leaves out for now: imported concepts get new ids, so nothing links them to it.
- **Replacing the current Nesso:** how its users move to this one, such as whether its own update installs this app, is decided with milestone 5. The import and its dialog are deleted a few months after that; whoever comes later can import with an earlier version and then update.
- **Reading plugin:** highlighting creates an excerpt, which becomes a concept when you rewrite it in your own words. Agreed direction, to pick up when the plugin is designed. Sources and excerpts open inside the project and don't appear in the Explorer.
- **Fixed content in the right panel**, such as a timer or a chat: only if a real plugin needs it.
- **Functions shared between plugins:** when a real case needs them. OpenCode Rune already has a similar model (`Contracts`).

### Risks

- Rune is at 0.0.1, with no releases and a changing API.
- Flat records: a map of 500 concepts means 500 more records.
- PsychoScript is young: its limits and performance are known only for the two plugins tried.
- Plugin record types are public contracts: an incompatible change breaks whoever uses them.
- A plugin can still freeze the window: PsychoScript can't stop one slow regular expression, and stops some built-in functions late. Accepted while all plugins are ours; to solve before others install theirs. A thread of its own isn't enough, because views run on the window's.
- A permission error reveals that a record exists, and its type, to a plugin that can't read it; never its content. Nesso's commands do the same. Accepted while all plugins are ours; to solve everywhere before opening to agents and other people's plugins.
- Nesso's current plugins (React) must be rewritten.

### Reported upstream

Checked at every Rune update. A line goes away once its fix is in use here.

- [psychoscript#320](https://github.com/anomalyco/psychoscript/issues/320): a slow regular expression can't be stopped, and built-in functions stop late. Until then a plugin can freeze the window (see "Risks").
- [rune#11659](https://github.com/anomalyco/rune/issues/11659): the rename field of `Tree` has an accessible name in English only. Once fixed, pass it the translated text.
