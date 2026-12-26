# Nesso on Rune: plan

Where we want to go, and why. Current phase: **building milestone 4, sync through a folder**. The image in the README, `.github/roadmap.svg`, shows it too: update both together.

How to read it: what is written here is decided, unless it is marked **Proposal**. The mark on a section covers all of it. What is built leaves this file, which gets shorter over time; past versions are in Git. The rules and reasons that the code doesn't show go in [ARCHITECTURE.md](ARCHITECTURE.md), and the plugin API in [docs/plugins.md](docs/plugins.md).

## 1. Goal

A modern, fast, customizable, and extensible learning app that covers the whole path: **source → excerpt → note → map → review**.

- It works locally and offline. After that come sync through a shared folder and a backend with basic authentication.
- The design is modular and made to last: a minimal core, with everything else in versioned plugins that have a manifest.
- It ships with a set of study plugins, and anyone can write their own.
- External agents connect to the local Nesso, use it as a person would, and write, test, and publish plugins with ease.
- Desktop first, mobile later.

Out of the plan for now: web, real-time collaboration, automatic layout, functions shared between plugins.

## 2. Milestones

The basic app, review, and agents are done. The next ones, in this order for now, each defined when its turn comes:

4. **Sync through a folder.** It comes before the release because the current Nesso has it, and whoever moves to this app would lose it.
5. **Release:** finding and installing external plugins, publishing, Windows and Linux.
6. **Reading:** PDF, sources, excerpts. It comes after the release because the current Nesso doesn't have it, so nobody loses anything by moving.
7. **Backend:** sign-in and encrypted sync.
8. **Mobile:** a small app for iPhone and Android, to review, read, and add concepts on the go, with maps only to look at. It comes after the backend because on iPhone an app reaches a shared folder with more limits, so it probably needs that sync.

### To try by hand

The maintainer goes on using the app on real projects while the rest is built. If they go back to the current Nesso for something, we find out why.

What needs gestures or a real window is merged after its tests and listed here. Remove each once tried.

- Writing a name on the map with an input method such as Japanese, by someone who uses one: where the system's window of suggestions opens. Accents went well.
- With a name that isn't a theme in `settings.json`, the installed app opens in Kernel and says so, and the file stays as it was.
- With an empty document, "Import JSON" from the "…" menu at the top of the window brings a project back.
- In the settings, go back to an older backup: the document changes without closing, and "Undo" in the message brings back what was there.
- After opening and closing Nesso a few times, the document still has one computer: `sqlite3 -readonly nesso.db "SELECT count(*) FROM computers"`, with Nesso closed, gives 1. On a Mac we haven't seen yet that the file's identity stays the same.
- In the settings, choose for the backups a folder on an external disk, then open Nesso without the disk: it says so, the document is saved all the same, and connecting the disk and pressing "Retry" makes the backup. The same with a folder on a network share: some may refuse the full flush that `sync` asks for on macOS, and then every backup there would fail.
- After moving the installed app to another folder, the row of the `nesso` command in the settings says that the link leads elsewhere, and "Install" corrects it.
- With an older release opened from its dmg, without installing it: the settings offer "Download", which opens the dmg of the new version in the browser.

### Technical trials

Each one opens the milestone that needs its answer. If it fails, we stop and revisit the decision behind it.

- **CLI** (3). An agent creates, tests, and fixes a plugin without help.
- **PDF** (6). Try `reader-rune-view` from `anomalyco/darkline` (MIT or Apache 2.0): a viewer that embeds in Rune, with text selection. It uses a different Rune revision from ours. Succeeds if a saved passage is found again after reopening.
- **Windows and Linux** (5). On Windows, a program with a window doesn't normally write to the terminal: check whether `nesso` needs a small second executable there. The host doesn't compile there yet: how `nesso` reaches the open window, and how a document is told from its copy, use what only Unix has. The storage also locks the data folder, and waits until it is on disk, by opening it as a file: Windows normally refuses, so the document probably won't open there until that is changed. New ids also rest on weaker random sources there: check whether they are enough. On Linux, check that commands run on a machine without a display. There other users may also be able to read the data folder, which on macOS they can't: create it readable only by its owner. On Linux Rune has no native menus, so right-clicking in a note opens nothing until we show its menu with ours, through `Menu::from_popup_menu`.
- **`nesso` in the terminal** (5). On Windows and Linux the settings don't install it yet: how depends on how the app gets there, and an AppImage, for example, runs from a folder that changes each time. On macOS, an app just downloaded and never moved also runs from such a folder, under `/AppTranslocation/`, and a link to it would soon lead nowhere: refuse to install it from there.
- **Mobile** (8). Rune and the engine of the plugins support iOS and Android. Compile the core and the host for both: succeeds if they need only small changes, so that what is left is the interface, with one screen at a time and touch instead of hover, right click, and shortcuts. Check also what Apple allows for plugins by others, which are code that the app downloads.

## 3. Design

### Levels

| Level | Question | Contains |
|---|---|---|
| Plugin | What do you do with it? | maps, reading, review, import/export, themes |
| Host | Where is it saved, who connects? | storage, network, commands, plugin runtime, sync |
| Core | What is valid? | records, operations, undo, references, permissions |

The backend is not a host: it can't read the data, so it can use neither the core's rules nor plugins.

### Data

**Projects**

- Whether a project is pinned is data, so it syncs.

**Relation types**

Always write "record type" in full: **relation types**, such as "causes", are content chosen by the person studying.

A new arrow has no label until it gets a name. The current Nesso does this with a hidden default type.

**Saving**

Still to build, each with the part that needs it:

- **When a plugin brings a new version of its type**, the document opens as it is, and the records are converted when the plugin is enabled, also those that sync keeps hidden, which today a new declaration deletes for good. If that fails, they stay as they were and only that plugin isn't enabled, which is what happens today whenever there are records.
- **A lasting history** is designed with agents and sync. Until then the author of a change is only on its undo step, and who made the earlier changes won't be known. It also brings changes from the CLI with the window closed, which until then can only read, because undo steps are lost when the document closes.

**What is not data**

The open project, selection, open note, zoom, and panels are **app state**: they stay out of undo and sync, and change through commands.

### Commands

Still to build:

- **A command that needs the window**, such as selecting a concept or opening a note, declares it and returns a clear error without one. All others will work without a window once there is a lasting history (see "Data").

### Plugins

Bundled plugins use the same API as everyone else's, with no private access. What they lack is added to the API for all plugins.

Each plugin's details are decided when that plugin is designed. The API can change until others start writing plugins, when this app replaces the current Nesso.

**API**

Agents and sync will write operations in the same shape as `apply`.

- There is no `watch`.
- View state, such as the current card of a review, stays in the plugin. For an animation the plugin uses a timer, which also causes a redraw.
- There is no list that draws only the rows on screen. The first plugin with a long list adds it, with the `virtualList` of `rune-psychoscript`, and its `around_read` so that the rows can read the document.
- Images, notifications, and network are capabilities to declare, added when a plugin really uses them. For files, see "Files" in `docs/plugins.md`.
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
- **In the header,** a plugin has only the tab of its view and its commands in the "…" menu, so it doesn't compete for room with the buttons there.
- No lock for the map, which the current Nesso has.

**Writing a view**

The first components are there (see "Components" in [docs/plugins.md](docs/plugins.md)). What remains:

- We offer those that Maps and Review use, and add one when a plugin needs it, because each has to be kept for a long time. Before others start writing plugins there are at least a text field, a checkbox, and a menu: a plugin can draw other controls by itself, but not a text field, which has to keep its cursor and text.
- **Types** for an editor or `tsc` wait (see "Agents"). When they come, they are generated with the documentation from a single definition of the API, so that nobody keeps a second copy by hand. TSX is the form of the examples and of new plugins because of them: they tell an agent what each function and component takes, and find mistakes before the code runs.

**Languages**

Chinese, which the current Nesso has, comes later.

**Wide permissions**

Once plugins by others can be installed, the person sees that one has `"read": "all"` or `"write": "all"` before accepting.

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

To decide with Reading: what Export takes with a project. It follows the references between the records of plugins both ways, so a project could bring the excerpts of another that has the same source.

**Publishing**

A normal `npm publish` from the author's account, with no registry or package manager of our own. Nesso finds plugins in a public list, one line each with the id and the npm package, and downloads them itself, so whoever uses it doesn't need npm or GitHub.

- **In the settings,** the page of the plugins gets a search in the list, and each plugin a page of its own, opened from its row: author, version, what it can read and write, and its README. It is what a person needs to decide whether to trust one.
- **Only npm, not GitHub too:** a published version never changes there, and two sources would double installing, updating, and checking.
- **To enter the list,** once, the author opens an issue that has only the name of the package, with a link that `nesso plugin check` gives already filled in, or through their agent, which first asks them. A workflow downloads the package, checks it, and reads its id: if nobody has it, it adds the line and closes the issue, otherwise it answers what to fix. New versions need nothing more. Once there is a backend, a "Publish" button in the app can add the line without a GitHub account: before, the key to write in the list would have to be in the app, where anyone could take it.
- **The list, and not a keyword on npm,** because there an id could belong to two plugins, those of the current Nesso would show up, and we couldn't take away a harmful one. It is in a repo of its own, so the workflow can't change the code of Nesso. An issue can come from anyone: the workflow takes only a package name from it, and never runs the plugin's code where it can write.
- **We don't approve plugins:** every one would wait for us, and the sandbox already limits what it can do. The page of a plugin says so.
- **When a plugin goes away,** its records stay in the document, as for one that is off. If its author takes it off npm, it goes on working from the copy on the computer, and its page says that it gets no more updates. If it is harmful, we don't remove its line but mark it as blocked, with the reason: Nesso turns the plugin off and tells the person why.
- **Plugins update by themselves.** Nesso asks only when the new version wants to read or write more than the person agreed to, as for a plugin in a folder; until they answer, the version from before keeps running.
- **Themes by others** follow the same path, and show in the same search, marked as themes and with their colors. Installing one asks nothing more, because it runs no code and reads nothing. It is then chosen where themes are today. `nesso plugin dev`, which now refuses them, loads one too, so that an agent can show it while writing it.
- **Without publishing,** a plugin is loaded from a folder with `nesso plugin dev`. A button for it in the settings can come later, for who doesn't use the terminal.
- **A plugin whose manifest can't be read** has no id, so the CLI can't say why its commands are missing, nor keep its name from an agent. To solve with the first plugins from others.

### Interface

The navbar stays as in the current Nesso. A plugin adds nothing to the Explorer, and extends the window in three places:

- **View:** fills the central content. With several, each has a tab in the navbar. A view's controls live in the view.
- **Section:** a block in the right panel. Still to build is reordering and hiding them, once there are at least two.
- **Commands:** in the "…" menu of the navbar.

**Shortcuts** also go in `settings.json`, which will be included in the backup.

The right panel shows the details of what is selected, whichever view is open. No plugin takes over the whole panel.

The sections still to build, for example:

| Selection | Plugin sections |
|---|---|
| Concept | Review: next date. Reading: linked excerpts |
| Excerpt | Reading: text, source, create concept |
| Nothing | Reading: project sources |

Each "…" menu acts on what it sits next to: that of the right panel on what is selected, those of the Explorer on a group or a project. That of the navbar has only commands of plugins, and acts on the open project or on the graph, whatever is selected. It is there because the navbar is the one place that is always there, also with nothing in the document, with the panel hidden, or with a concept selected.

The right panel can shrink to 200 px, as today, and every section has to fit.

**Selection**

Still to build:

- **What:** also the records a plugin makes selectable, such as an excerpt or a source. Not groups, nor internal records such as nodes and answers.
- **How:** also a command.
- Selecting doesn't move the view: "show on map" is a separate command.
- Text highlighted with the cursor is not a selection: the excerpt is, once created.

**First launch**

- The navbar has only the "…" menu, to import a file. Undo, redo, and the rest appear once there is something to show.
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

The CLI, scripts, and the two permissions, read or read and edit, are in `ARCHITECTURE.md`, with how the window asks for them. What is left has no milestone, and waits for someone who needs it:

- Leaving out single projects from the **permissions** of an agent can come later.
- Installing a plugin, widening permissions, and publishing always need a person's confirmation.
- Limit: a program running under the user's account can still read Nesso's files. Permissions prevent mistakes and abuse through Nesso, not a hostile program.

**Trying a plugin on a copy** of the document, in a window of its own, when the person asks: `nesso plugin dev` loads it on the real one. The agent proposes it when a mistake would cost more, such as with a plugin that changes or deletes many concepts.

**Scenes** can't yet drag, double click, write in a field, use the color picker, look at what a command returns, expect that one is refused, choose what day it is, try a view as it is drawn for a picture, or show a theme. Each comes when a plugin needs it.

**`nesso plugin check`** checks the package before publishing, and comes with it.

**The documentation of the API is written by hand,** once, and `nesso plugin spec` prints it: errors already say what is accepted, so generating it, or types for an editor, waits until it is wrong too often. If an agent can't write a plugin starting from `nesso help`, those texts get better.

### Sync through a folder

Computers exchange operations through a folder that a service such as iCloud Drive or Dropbox shares, as in the current Nesso. Each writes only its own files there, so the service never has to choose between two versions of one.

- **Not encrypted by us:** protecting the folder is left to the service, and Nesso says so when it is set up.
- The backend uses the same merge.
- **A note written on two computers before they synced keeps both texts,** merged line by line: a line changed on both is there twice, one under the other, in the same order on every computer. Until someone presses "Done", which counts for every computer, a yellow strip on top of the note's field, like its heading, says so. The lines that came from the other computer are green, and the words that differ a darker green, because a line can be a long paragraph. The strip has two buttons with only an icon: an arrow, "Next", goes from one place to the next, and a tick, "Done", takes the strip and the colors away at once and leaves the text as it is. It doesn't ask first: a message, "Note checked", has "Undo". Editing the note doesn't remove them, or fixing the first place would hide the others. We don't keep the text from before the two changes, so a line deleted or changed on one side only can also come back.
- **Deleted on one computer and changed on another before they synced, it comes back,** with what hung from it, such as its relations and its place on the map, and a short message says why, one for all that came back together. It stays until it is closed, because it can arrive while nobody is looking. A deletion counts only for what its author had seen, so nothing written elsewhere is lost without a word. What nobody touched stays deleted.
- **Linking a computer when both it and the folder have a document, Nesso asks:** "Use the one in the folder", after a backup of this one, or "Add mine to it", which can give two concepts with the same name, because Nesso can't know whether they are the same. When one of the two is empty, it doesn't ask.
- **Going back to a backup takes every linked computer back,** because it is a change like any other. The dialog says so when sync is on. What another computer had changed and not sent yet still arrives.
- **What is deleted stays in the document's file and in the shared folder,** unseen, until there is a real cleanup, which has to know that every computer has read it. The sync page says so.
- **The settings have a "Sync" page, after "Backup":** how things are now, the shared folder, the computers with the date of their last change, and "Stop syncing", which leaves the document and the folder as they are. The folder is looked at every few seconds, so there is no "Retry".
- **When sync stops, a message says so outside the settings too,** as for a missing backup: why, and that the changes are saved here. Once for each problem, and not if it is over in a moment, such as a folder that comes right back.
- **"Remove", next to each other computer,** is for one no longer in use: it takes in what is left from it, sends a full file, and deletes its folder. If it is still in use it appears again by itself.
- **"Send again", always on the page,** writes the whole document again, for when another computer can't read the files of this one.

The core already joins what [several computers](ARCHITECTURE.md#several-computers) wrote, and the document keeps [all that this needs](ARCHITECTURE.md#files). The rest:

- **Each computer has a folder with numbered files,** written once and renamed into place: changes with their marks and the declarations they need, and now and then a full one, after which the earlier ones go. Nobody waits for the others, so months away are no special case. Only what is already on disk is sent.
- **Two computers must never have one identity:** their changes couldn't be told apart. A computer already takes a new one when its file is a copy. When only the shared folder can show it, as after an older copy was written over the document, it takes a new one too, and sends a full file.
- **Changes of a plugin's type in another version** are kept apart, passed on, and counted for the person, never dropped.

In two pieces: files and folder in the host, with a way back for a computer that wrote with its clock far ahead, which the others refuse even once the clock is right, because its marks stay ahead; the settings page and the strip on notes.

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

An image can't show a lost record, and a test can't say whether a view looks right: hence the rules in `AGENTS.md`.

To be reviewed during development if it proves unsustainable.

### Still to add

Prefer configuration of existing tools over scripts of our own.

| What | When |
|---|---|
| `nesso plugin check` on bundled plugins | with that command |
| `retro`, a skill that looks at past sessions for repeated corrections | when there are enough sessions to learn from |

## 5. Postponed and risks

### Postponed

- **Search inside notes.**
- **A row of formatting buttons above the note**, and **pasting from the web with its formatting**. At first the note editor has only Markdown and shortcuts, and pastes plain text.
- **Images, tables, formulas, and code blocks in notes.** They show as they are written, as in the current Nesso.
- **Heavy views:** a view is always drawn in full, as at every frame of a drag (times in [the README of Maps](plugins/maps/README.md)). If a real one is slow, use Rune's `view.Memo`, similar to React's `useMemo`, for its parts. It can't hold a `Scene`: a map would keep the layers that don't change in variables of the plugin. To check in use, on real maps and on a slower computer.
- **Replacing the current Nesso:** how its users move to this one, such as whether its own update installs this app, is decided at the end of the release milestone, when this app can take its place. Reading and the backend come after. The import and its dialog are deleted a few months after that; whoever comes later can import with an earlier version and then update.
- **Reading plugin:** highlighting creates an excerpt, which becomes a concept when you rewrite it in your own words. Agreed direction, to pick up when the plugin is designed. Sources and excerpts open inside the project and don't appear in the Explorer.
- **Fixed content in the right panel**, such as a timer or a chat: only if a real plugin needs it.
- **Exporting an image from a terminal** while the window is open. Today only the person can do it, from the "…" menu.
- **MCP** (`nesso mcp`), only if someone asks to use Nesso from the ordinary chats of Claude Desktop or ChatGPT, whose commands can't reach the computer. Claude Code, Codex, and OpenCode, also inside the desktop apps, use the `nesso` command. It would be a thin adapter with very few tools: run a script, read the documentation, work on a plugin. The chats in a browser need a server on the internet instead, so they wait for the backend.
- **Running the commands with a file off the window's thread,** if the wait, of 5 seconds or a little more, bothers in use.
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
