# Nesso on Rune: plan

Where we want to go, and why. Current phase: **building milestone 3, agents**. The image in the README, `.github/roadmap.svg`, shows it too: update both together.

How to read it: what is written here is decided, unless it is marked **Proposal**. The mark on a section covers all of it. What is built leaves this file, which gets shorter over time; past versions are in Git. The rules and reasons that the code doesn't show go in [ARCHITECTURE.md](ARCHITECTURE.md), and the plugin API in [docs/plugins.md](docs/plugins.md).

## 1. Goal

A modern, fast, customizable, and extensible learning app that covers the whole path: **source → excerpt → note → map → review**.

- It works locally and offline. After that come sync through a shared folder and a backend with basic authentication.
- The design is modular and made to last: a minimal core, with everything else in versioned plugins that have a manifest.
- It ships with a set of study plugins, and anyone can write their own.
- External agents connect to the local Nesso, use it as a person would, and write, test, and publish plugins with ease.
- Desktop first, mobile later.

Out of the plan for now: mobile, web, real-time collaboration, automatic layout, functions shared between plugins.

## 2. Milestones

The basic app and review are done. The next ones, in this order for now, each defined when its turn comes:

3. **Agents,** in this order:
   1. The Export and Import plugins (see "Export and import"). They are small, and try the permissions and the commands of plugins before agents use them.
   2. Settings: appearance, active plugins, backups, and the agents connected, with their permissions.
   3. The ready-made relation types.
   4. Commands for writing plugins.
   5. MCP.
4. **Sync through a folder.** It comes before the release because the current Nesso has it, and whoever moves to this app would lose it.
5. **Release:** installing external plugins, publishing, Windows and Linux, updates.
6. **Reading:** PDF, sources, excerpts. It comes after the release because the current Nesso doesn't have it, so nobody loses anything by moving.
7. **Backend:** sign-in and encrypted sync.

### To try by hand

The maintainer goes on using the app on real projects while the rest is built. If they go back to the current Nesso for something, we find out why.

What needs gestures or a real window is merged after its tests and listed here. Remove each once tried.

- On a system in Italian, the installed app opens in Italian, with the menu bar and the dialog to choose a file.
- Writing a name on the map with an input method such as Japanese, by someone who uses one: where the system's window of suggestions opens. Accents went well.
- With `{ "theme": "mist" }` in `settings.json`, the installed app opens in Mist, light and dark. With a name that isn't a theme it opens in Kernel and says so, and the file stays as it was.
- While you write in the window, an agent in a terminal asks to use the document: the request appears without taking the keyboard, and the command goes on after the answer.

### Technical trials

Each one opens the milestone that needs its answer. If it fails, we stop and revisit the decision behind it.

- **CLI** (3). An agent creates, tests, and fixes a plugin without help.
- **PDF** (6). Try `reader-rune-view` from `anomalyco/darkline` (MIT or Apache 2.0): a viewer that embeds in Rune, with text selection. It uses a different Rune revision from ours. Succeeds if a saved passage is found again after reopening.
- **Windows and Linux** (5). On Windows, a program with a window doesn't normally write to the terminal: check whether `nesso` needs a small second executable there. The storage locks the data folder, and waits until it is on disk, by opening it as a file: Windows normally refuses, so the document probably won't open there until that is changed. New ids also rest on weaker random sources there: check whether they are enough. On Linux, check that commands run on a machine without a display. There other users may also be able to read the data folder, which on macOS they can't: create it readable only by its owner. On Linux Rune has no native menus, so right-clicking in a note opens nothing until we show its menu with ours, through `Menu::from_popup_menu`.

## 3. Design

### Levels

| Level | Question | Contains |
|---|---|---|
| Plugin | What do you do with it? | maps, reading, review, import/export, themes |
| Host | Where is it saved, who connects? | storage, network, commands, plugin runtime, sync |
| Core | What is valid? | records, operations, undo, references, permissions |

- The **host** opens no window, but it links Rune, because the part of `rune-psychoscript` that runs scripts requires it.
- The backend is not a host: it can't read the data, so it can use neither the core's rules nor plugins.

### Data

**Projects**

- Whether a project is pinned is data, so it syncs.

**Relation types**

Always write "record type" in full: **relation types**, such as "causes", are content chosen by the person studying. How to merge two identical relations created on separate devices is decided with sync.

**Ready-made types** are a list inside the app, which grows over time, and not plugins as in the current Nesso: one vocabulary has been enough. It starts from the nine names the import already knows. The list of types suggests their names, and one enters the document only when a relation uses it, as when typing a new name. One already there in another language isn't suggested again.

A new arrow has no label until it gets a name. The current Nesso does this with a hidden default type.

**Saving**

Still to build, each with the part that needs it:

- **When a plugin brings a new version of its type**, the document opens as it is, and the records are converted when the plugin is enabled. If that fails, they stay as they were and only that plugin isn't enabled, which is what happens today whenever there are records.
- **A lasting history** is designed with agents and sync. Until then the author of a change is only on its undo step, and who made the earlier changes won't be known. It also brings changes from the CLI with the window closed, which until then can only read, because undo steps are lost when the document closes.
- **One owner at a time:** if the window is open, the CLI talks to it and changes show immediately. No always-on service.

**What is not data**

The open project, selection, open note, zoom, and panels are **app state**: they stay out of undo and sync, and change through commands.

### Commands

Still to build:

- **A command that needs the window**, such as selecting a concept or opening a note, declares it and returns a clear error without one. All others will work without a window once there is a lasting history (see "Data").

The interface shows "Rename" and "Pin", though both run `project.update`.

### Plugins

Bundled plugins use the same API as everyone else's, with no private access. What they lack is added to the API for all plugins.

Each plugin's details are decided when that plugin is designed. The API can change until others start writing plugins, when this app replaces the current Nesso.

**API**

Agents and sync will write operations in the same shape as `apply`.

- There is no `watch`.
- View state, such as the current card of a review, stays in the plugin. For an animation the plugin uses a timer, which also causes a redraw.
- There is no list that draws only the rows on screen. The first plugin with a long list adds it, with the `virtualList` of `rune-psychoscript`, and its `around_read` so that the rows can read the document.
- Images, notifications, and network are capabilities to declare, added when a plugin really uses them. For files, see "Export and import".
- No API for device state, such as zoom, until a plugin needs to keep it. To revisit if it annoys, in use, that a map always opens showing everything.

**Dependencies**

Plugins depend on each other's record types, never on each other's code. At first they share only data.

- Each record type has one owner, the only one who declares and migrates it. Others can read it only if they declare it, except those with `all`. The owner can't refuse: the data belongs to the person, who confirms once, when installing.
- A dependency can be optional: without it, the plugin works with fewer features.
- If a required one is missing, Nesso doesn't enable the plugin and says what to install.

Built when a plugin first reads another's data, probably with Reading and Review. Until then it stays open what happens to a plugin when the owner changes the format of the data it reads.

**Manifest**

Still to add to the one in `docs/plugins.md`; until they work, declaring them is an error:

```json
"uses": { "reading.excerpt": { "version": 1, "optional": true } }
```

- TypeScript types are generated from the declared fields, which the core checks.
- The id never changes after publishing, because it ends up in saved data.

**Relations on the map**

How they work is in [the README of Maps](plugins/maps/README.md); still to build:

- Dragging stays under 16.7 ms a frame in a release build with 200 concepts and their relations.

**Controls of the map**

- **Cmd+B, Cmd+I, and Cmd+Shift+X** for the style of the selected concepts, as today, once plugins can declare shortcuts with Cmd.
- **In the header,** a plugin has only the tab of its view, so it doesn't compete for room with the buttons there.
- No lock for the map, which the current Nesso has.

**Writing a view**

The first components are there (see "Components" in [docs/plugins.md](docs/plugins.md)). What remains:

- We offer those that Maps and Review use, and add one when a plugin needs it, because each has to be kept for a long time. Before others start writing plugins there are at least a text field, a checkbox, and a menu: a plugin can draw other controls by itself, but not a text field, which has to keep its cursor and text.
- **Types** for an editor or `tsc` come with the single definition of the API (see "Agents"), so that nobody keeps a second copy by hand. TSX is the form of the examples and of new plugins because of them: they tell an agent what each function and component takes, and find mistakes before the code runs.

**Languages**

Choosing the language by hand comes with the settings, and Chinese, which the current Nesso has, later. Changing it enables the plugins again, because they read their texts when they start.

**Export and import**

Two plugins with only commands, as in the current Nesso, in the "…" menu of the right panel:

- **Export** saves the open project, with its map, or the whole graph, as JSON or as a PNG image. JSON comes first, then the image, which needs a way to draw a view.
- **Import** reads an exported JSON file and adds what it holds, always as a copy with new ids. If the file has records of a plugin that isn't there, it adds nothing and says which one is missing. It isn't the import from the current Nesso, which is part of the app and is deleted after the move.

What they need from the plugin API, for every plugin:

- **`"read": "all"` and `"write": "all"`** in the manifest, instead of a list of record types: every type, those of other plugins too. Export reads all, Import writes all. Once plugins by others can be installed, the person sees it before accepting.
- **A plugin never touches the disk nor opens a dialog.** A command declares that it gives a file, with `"returns": "file"`, and returns its name and contents; or that it takes one, with a parameter of type `file` and its extensions. In the window Nesso opens the system's dialog, in the terminal it prints the file or reads the one at the path given. So one command works for people and agents, and a plugin gets only the file that was chosen.
- **A parameter with a label is asked to the person,** in a dialog that Nesso draws before running the command. In the terminal it is an option like any other.
- **`"personal": true` on a record type** says that its records are about the person who studies and not about the content, such as the ratings of Review. It blocks nothing. Export leaves them out unless the person ticks its one box, `include-personal`, off at first: otherwise whoever receives a project would also get the review schedule of who made it.
- **`nesso.types()`** gives the record types of the document, with their declarations.

**The JSON file** holds the same records as the document, those of plugins too, written in the same way and with the declarations of their types. A `@context` makes it JSON-LD, so other programs can read it. Nothing is lost, and there is no second format to convert and keep up to date.

**The image:** Rune can draw a part of the window at any scale (`Tx::capture_subtree_with`). To try when it is built: a map larger than the window.

**Review**

How it works is in [its README](plugins/review/README.md). Relations and excerpts, statistics, and a review across all projects can come later.

Before this app replaces the current Nesso, a long history has to stop slowing the view down: it reads and calculates every rating at each drawing, so at about 55,000 ratings it passes the 250 ms a view can take, and stops. The likely remedy is to calculate a concept again only when its ratings change.

**Examples of other plugin records**

**Proposal.** Decided when each plugin is designed.

| Plugin | Record type | Contents |
|---|---|---|
| Reading | source: the material you study, such as a PDF or a web page | title, address or file |
| Reading | project source | source, project |
| Reading | excerpt: a passage you highlight in a source | source, text, location in the source |

**Publishing**

A normal `npm publish` from the author's account, with no registry or package manager of our own. Nesso finds plugins through the `nesso-plugin` keyword, as today, and downloads them itself, so whoever uses it doesn't need npm.

- **Only npm, not GitHub too:** a published version never changes there, and two sources would double installing, updating, and checking.
- **No list of approved plugins** at first: every plugin would wait for us, and the sandbox already limits what one can do. We add it if harmful plugins appear.
- **Without publishing,** a plugin is loaded from a folder, by a person or by an agent, once a person confirms. This comes with the commands for writing plugins.
- **A plugin whose manifest can't be read** has no id, so the CLI can't say why its commands are missing, nor keep its name from an agent. To solve with the first plugins from others.

### Interface

The navbar stays as in the current Nesso. Neither it nor the Explorer is extensible, apart from view tabs. A plugin extends the window in two places:

- **View:** fills the central content. With several, each has a tab in the navbar. A view's controls live in the view.
- **Section:** a block in the right panel. Still to build is reordering and hiding them, once there are at least two.

**Settings** is a dialog. It chooses the theme, and takes the light and dark switch from the bottom of the Explorer, adding a way back to following the system. When the theme changes, the views of plugins have to be drawn again: they are kept until light or dark changes, or what they read.

What the person chooses there, such as shortcuts, active plugins, and language, goes in `settings.json`, which stays on this computer and is included in the backup. `window.json` keeps only how the window was left. They are apart because losing the width of a panel doesn't matter, while losing one's shortcuts does: if `settings.json` can't be read, Nesso says so and never overwrites it. It is a file and not part of the database so that it can be read before the document opens, even a damaged one, and corrected by hand. So far it has the permissions of agents and `"theme"`, the name of the theme, corrected by hand until there is the dialog. With the dialog it takes light or dark from `window.json`, as `"dark"`, true or false; without it, Nesso follows the system.

**Backups in the settings:** restoring any of the backups, also when the document opens, after saving the current one; saving a copy anywhere; and choosing the folder they go in, for example on another disk.

**`nesso` in the terminal:** a button in the settings puts it on the `PATH`, since the installed app keeps the program inside its own folder.

The right panel shows the details of what is selected, whichever view is open. No plugin takes over the whole panel.

The sections still to build, for example:

| Selection | App sections | Plugin sections |
|---|---|---|
| Concept | | Review: next date. Reading: linked excerpts |
| Excerpt | | Reading: text, source, create concept |
| Nothing | | Reading: project sources |

Each "…" menu acts on what it sits next to. Still to build is the one of the right panel when nothing is selected, for the open project or for the graph, with plugin commands only. The current Nesso has it in the navbar; here it is next to the name of what it acts on, where the menu of a concept already is, and the navbar stays lighter. With the panel hidden or a concept selected it takes one more step, which is fine for something done rarely; if it annoys, those commands also go in the search, under "Commands".

The right panel can shrink to 200 px, as today, and every section has to fit.

**Selection**

Still to build:

- **What:** also the records a plugin makes selectable, such as an excerpt or a source. Not groups, nor internal records such as nodes and answers.
- **How:** also a command.
- Selecting doesn't move the view: "show on map" is a separate command.
- Text highlighted with the cursor is not a selection: the excerpt is, once created.

**First launch**

- The navbar appears once there is something to show.
- **No guided introduction:** one short hint appears on the map when it helps. Those for the first concept and for connecting two are there. The current Nesso has a four-step introduction with an example graph; hints are less to build and leave no example to delete. We add one only if people get stuck with the hints alone.

### Components

Still to build:

- **The other components we use**, re-exported from Rune Kit, plus the few it lacks. They arrive when a screen needs them. We adapt them first through the theme, and with our own code only where that isn't enough.
- **A web gallery**, perhaps, as a catalog for plugin authors.

| Rule | Checked by |
|---|---|
| Plugins take colors only from the theme, except those the person chose, which are data | `nesso plugin check` |
| Plugins don't build their own controls | `nesso plugin check` only warns, since plugins need clicks and drags |
| One component per purpose; differences are named variants, not free styling | review |
| What appears in two places moves to `crates/ui` | review |

### Agents

The CLI, scripts, and the two permissions, read or read and edit, are in `ARCHITECTURE.md`, with how the window asks for them. Still to build:

- **MCP** is a thin adapter (`nesso mcp`) for clients without a terminal, such as Claude Desktop and ChatGPT. It needs very few tools: run a script, read the documentation, work on a plugin.
- The person can change or revoke the **permissions** of an agent in the settings. Leaving out single projects can come later.
- Installing a plugin, widening permissions, and publishing always need a person's confirmation.
- Limit: a program running under the user's account can still read Nesso's files. Permissions prevent mistakes and abuse through Nesso, not a hostile program.

**Trying a plugin while it is written.** `nesso plugin dev` loads it from its folder in the Nesso that is open, on the real document, and reloads it on every save, so the person tries it while the agent writes it.

- The person confirms the first time, seeing what the plugin can read and write. Reloading doesn't ask again, unless it wants more.
- Enabling a plugin that was refused before must forget the refusal, or a mistyped command would still say that the plugin couldn't be enabled.
- **On a copy** of the document, in a window of its own, when the person asks. The agent proposes it when a mistake would cost more, such as with a plugin that changes or deletes many concepts.
- What the agent tries by itself, such as clicks and tests, never runs on the real document.
- While a plugin is being written, the format of its data often changes, and Nesso refuses it if there are records of the old one. It offers to delete those of that plugin, after asking.

**Scenes.** A plugin comes with a small sample document and some scenes, each a situation to show, such as "no concepts" or "ten to review", as the app has for its own checks. Images, clicks, and tests run on them, without a window and without touching the person's data.

**One definition of the API.** Types, manifest schema, and documentation are generated from it, so they can't drift apart.

**Commands for writing a plugin,** to start with. One that turns out useless when an agent tries to write a plugin alone is removed.

| Command | What it does |
|---|---|
| `nesso plugin spec` | prints the current API, for people and agents |
| `nesso plugin new` | creates a plugin that works and passes its tests |
| `nesso plugin dev` | loads it in the app and reloads it on every save |
| `nesso plugin test` | runs its tests on its scenes, without a window |
| `nesso plugin snap` | image and structure of a scene |
| `nesso plugin check` | checks the package before publishing |

**How an agent learns to write one:** from the CLI alone, which works with any agent that has a terminal and always describes the version installed. There is no skill, which would be a second copy to install and keep up to date.

- `nesso help` says in one line that plugins can be written, and `nesso help plugin` explains how the work goes. The whole API is in `nesso plugin spec`.
- `nesso plugin new` also writes a short `AGENTS.md` that points to these commands, for whoever opens the plugin later.
- If an agent can't write a plugin starting from `nesso help`, those texts get better.

### Sync through a folder

Computers exchange operations through a folder that a service such as iCloud Drive or Dropbox shares, as in the current Nesso. Each writes only its own files there, so the service never has to choose between two versions of one.

- **Not encrypted by us:** protecting the folder is left to the service, and Nesso says so when it is set up.
- Merging the changes of two devices is the hard part, and the backend uses the same.

### Backend

The server receives **encrypted** data and can't read it. The declarations of plugin record types are synced with their records. Search and plugins always run on the device. Losing every device requires a **recovery key**.

**Proposal:**

- The server starts as transport: authentication, devices, and exchange of operations. It shares only the message format; the device that receives the changes applies the rules and merges them, so offline always works.
- Sign-in and key are separate: recovering the account isn't enough to recover the data. That takes another connected device or a recovery key.
- The server still sees accounts, devices, times, and sizes.
- A future web version will have to decrypt in the browser.

### Compatibility

Five contracts can't change freely from when this app replaces the current Nesso, after the release milestone. From then on every format change converts the data already written. Until then a change can make a document unreadable: the current Nesso stays the main one, and its backup is imported again.

| Contract | Used by | Version |
|---|---|---|
| Data | everyone | one per record type |
| Operations | app, plugins, CLI, MCP, sync | with the format |
| Commands | palette, CLI, MCP | with the API |
| Plugin API and manifest | plugins | `major.minor`, as today |
| Exported file | import, export | with the format of the document |

Declare the plugin API 1.0 only when Maps, Reading, and Review all work on it: so after the release, and until then plugins by others use a 0.x version, which can still change.

**From 1.0 on,** so that plugins written by others keep working:

- **A 1.x version only adds.** Names, parameters, and meanings stay, also those of the commands that plugins run.
- **A plugin declares the lowest version it needs,** and works on every later one with the same major. Today Nesso accepts only the identical version; this changes before 1.0.
- **A breaking change makes a 2.0,** and for a while Nesso accepts version 1 too. Its `entry.js`, which nearly every call goes through, translates the old calls into the new ones.
- **A small sample plugin for each published version,** never changed afterwards, runs in the tests.
- **A wrong value is always an error.** If it were ignored, plugins could come to rely on it, and it couldn't get a meaning later.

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
| `nesso plugin check` on bundled plugins | with the CLI |
| A release workflow for macOS, started by a `v*` tag: `rune bundle` signs the app and has Apple approve it. Updates wait for the release milestone | to decide |
| `retro`, a skill that looks at past sessions for repeated corrections | when there are enough sessions to learn from |
| `SECURITY.md` | before giving the app to anyone |
| `CHANGELOG.md`, the release process, and a `release` skill | with the release workflow |

## 5. Postponed and risks

### Postponed

- **Search inside notes.**
- **A row of formatting buttons above the note**, and **pasting from the web with its formatting**. At first the note editor has only Markdown and shortcuts, and pastes plain text.
- **Images, tables, formulas, and code blocks in notes.** They show as they are written, as in the current Nesso.
- **Heavy views:** a view is always drawn in full, as at every frame of a drag (times in [the README of Maps](plugins/maps/README.md)). If a real one is slow, use Rune's `view.Memo`, similar to React's `useMemo`, for its parts. It can't hold a `Scene`: a map would keep the layers that don't change in variables of the plugin. To check in use, on real maps and on a slower computer.
- **Replacing the current Nesso:** how its users move to this one, such as whether its own update installs this app, is decided at the end of the release milestone, when this app can take its place. Reading and the backend come after. The import and its dialog are deleted a few months after that; whoever comes later can import with an earlier version and then update.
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
