# Nesso on Rune: plan

Where we want to go, and why. Current phase: **designing milestone 5, release**. The image in the README, `.github/roadmap.svg`, shows it too: update both together.

How to read it: what is written here is decided, unless it is marked **Proposal**. The mark on a section covers all of it. What is built leaves this file, which gets shorter over time; past versions are in Git. The rules and reasons that the code doesn't show go in [ARCHITECTURE.md](ARCHITECTURE.md), and the plugin API in [docs/plugins.md](docs/plugins.md).

## 1. Goal

A modern, fast, customizable, and extensible learning app that covers the whole path: **source → excerpt → note → map → review**.

- It works locally and offline, and syncs through a shared folder. After that comes a backend with basic authentication.
- The design is modular and made to last: a minimal core, with everything else in versioned plugins that have a manifest.
- It ships with a set of study plugins, and anyone can write their own.
- External agents connect to the local Nesso, use it as a person would, and write, test, and publish plugins with ease.
- Desktop first, mobile later.

Out of the plan for now: web, real-time collaboration, automatic layout, functions shared between plugins.

## 2. Milestones

The basic app, review, agents, and sync through a folder are done. The next ones, in this order for now, each defined when its turn comes:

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
- On a Linux desktop, best with Wayland, right-click in a note and in a name being written in the Explorer: the menu opens at the pointer, "Copy" and "Paste" work with other apps, and going to another window closes it.
- Download a release and open it without moving it: the row of the `nesso` command says to move Nesso to Applications. From there, "Install" works.
- With an older release opened from its dmg, without installing it: the settings offer "Download", which opens the dmg of the new version in the browser.
- In a synced note with two changed passages, use Next repeatedly with the pointer and keyboard. It should scroll to each passage and then return to the first. On a narrow panel the words wrap and both buttons stay visible; check their tooltips and screen-reader names.

With two Macs:

- In iCloud Drive, and then in Dropbox: a change on one appears on the other within a minute, also after a night asleep. With "Optimize Mac Storage" on and the files removed from the disk, Nesso downloads them again by itself, and the window never waits.
- One Mac offline for some days while both write, also in the same note: both end up equal.
- Edit the same concept note and project note on both Macs before they sync. Each Mac marks the other's lines. Edit again with the strip showing, then press Done: the text stays as edited, and both strips disappear when they sync. Use Undo on the Mac that pressed Done, before any other change; check that the strip returns on both.
- The folder on an external disk: without the disk Nesso says so and doesn't make the folder, and with it again it goes on.
- Link the second Mac just after making the folder, before anything has arrived: it says that the files aren't there yet, or ends up with the same document.
- Restore the data folder from Time Machine on one of them: nothing is lost, and the page shows a new computer.
- Keep writing in a note while a change arrives: sync waits while you type. Leave the field or stop typing for 30 seconds with the cursor still there: the edit is saved and sync continues. While one Mac is offline, delete a concept on the other and change it on the offline Mac. Reconnect and check that the concept and its relations return with one persistent message.
- With both Macs already holding notes, try each choice in the shared-folder question. Check that using the folder leaves a backup, and that adding both keeps both sets of concepts.
- Go back to a backup while linked and see the other Mac go back too. Remove the other Mac from Sync, then use it again and see it reappear. Try Send again when the other Mac has an unreadable sync file.

On Windows 11, version 24H2 or later, with a test document:

- Double-click `nesso.exe` in File Explorer. Only Nesso's window should appear. Run `.\nesso.exe help` from PowerShell and Command Prompt; it should print there. Run `.\nesso.exe` without a command; the prompt should come back when you close the window. Try Ctrl+C on a command still running.
- Switch between light and dark and resize the window as small as it goes. Check that the title bar and its buttons stay usable, including after moving to a display with a different scale.
- Open Settings with Ctrl+, and visit General, Plugins, Backups, Sync, Agents, and About. Pick a backup folder with spaces and accents in its name using the file picker. Check how the path is shown.
- Copy and paste `è` and `日本` into a note, and try typing Japanese with the system input method. Run an agent command while Nesso is open and again after closing it.
- Before the first Windows release, have someone download and double-click unsigned Setup and check the warning on a real Windows 11 PC. From Agents, install the terminal command and try it in a new terminal started from the desktop. Open Nesso with `NESSO_DATA` unset and save a test note. Verify that `C:\Users\<name>\Nesso\nesso.db` holds the note before the signed update, after the update, and after uninstalling. The automated test sets `NESSO_DATA` itself, so it does not check the default.

On a real Linux desktop, once there is a release for it. In GNOME and in KDE, better if one with Wayland and one with X11:

- Run the command on the release page in a terminal, then add it to the README. Nesso is in the applications menu with its icon and opens from there, and its window has the same icon in the dock or the bar. After logging out and in, `nesso help` works in a new terminal.
- With the next release, the window offers "Restart", and the document is as it was. Run that command again with the window open: it goes on working, and the new version opens the next time.
- `nesso --uninstall-linux` takes it out of the menu, and `~/.local/share/nesso-rune` stays.
- With the current Nesso installed from its `.deb`, both open from the menu, each with its icon, and `nesso` in the terminal is this one.

### Technical trials

Each one opens the milestone that needs its answer. If it fails, we stop and revisit the decision behind it.

- **CLI** (3). An agent creates, tests, and fixes a plugin without help.
- **PDF** (6). Try `reader-rune-view` from `anomalyco/darkline` (MIT or Apache 2.0): a viewer that embeds in Rune, with text selection. It uses a different Rune revision from ours. Succeeds if a saved passage is found again after reopening.
- **Windows after release**. The Store, and then perhaps SignPath's free signature, wait until this app replaces the current one. Until [PsychoScript uses the system's randomness on Windows](https://github.com/anomalyco/psychoscript/issues/540), the ids that plugins make there depend only on the time they start: two could be equal only if they start in the same instant, so publishing doesn't wait for it.
- **Mobile** (8). Rune and the engine of the plugins support iOS and Android. Compile the core and the host for both: succeeds if they need only small changes, so that what is left is the interface, with one screen at a time and touch instead of hover, right click, and shortcuts. Check also what Apple allows for plugins by others, which are code that the app downloads.

## 3. Design

### Data

**Relation types**

Always write "record type" in full: **relation types**, such as "causes", are content chosen by the person studying.

**Saving**

Still to build, each with the part that needs it:

- **When a plugin brings a new version of its type**, the document opens as it is, and the records are converted when the plugin is enabled, also those that sync keeps hidden, which today a new declaration deletes for good. If that fails, they stay as they were and only that plugin isn't enabled, which is what happens today whenever there are records.
- **A lasting history** is designed with agents and sync. It keeps the author of each change and lets the CLI edit with the window closed (see [the current limit](ARCHITECTURE.md#agents-and-the-cli)). Who made the earlier changes won't be known.

### Commands

Still to build:

- **A command that needs the window**, such as selecting a concept or opening a note, declares it and returns a clear error without one. All others will work without a window once there is a lasting history (see "Data").

### Plugins

Each plugin's details are decided when that plugin is designed. The API can change until others start writing plugins, when this app replaces the current Nesso.

**API**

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
- **Types** for an editor or `tsc`, and generated API documentation, wait until the documentation is wrong too often: errors already say what is accepted. When they come, both are generated from a single definition of the API, so that nobody keeps a second copy by hand. TSX is the form of the examples and of new plugins because of them: they tell an agent what each function and component takes, and find mistakes before the code runs.

**Languages**

Chinese, which the current Nesso has, comes later.

**Wide permissions**

Once plugins by others can be installed, the person sees that one has `"read": "all"` or `"write": "all"` before accepting.

**Review**

How it works is in [its README](plugins/review/README.md). Relations and excerpts, statistics, and a review across all projects can come later.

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
- **To enter the list,** once, the author opens an issue that has only the name of the package, with a link that `nesso plugin check` gives already filled in, or through their agent, which first asks them. The command comes with publishing and checks the package before it is published. A workflow downloads the package, checks it, and reads its id: if nobody has it, it adds the line and closes the issue, otherwise it answers what to fix. New versions need nothing more. Once there is a backend, a "Publish" button in the app can add the line without a GitHub account: before, the key to write in the list would have to be in the app, where anyone could take it.
- **The list, and not a keyword on npm,** because there an id could belong to two plugins, those of the current Nesso would show up, and we couldn't take away a harmful one. It is in a repo of its own, so the workflow can't change the code of Nesso. An issue can come from anyone: the workflow takes only a package name from it, and never runs the plugin's code where it can write.
- **We don't approve plugins:** every one would wait for us, and the sandbox already limits what it can do. The page of a plugin says so.
- **When a plugin goes away,** its records stay in the document, as for one that is off. If its author takes it off npm, it goes on working from the copy on the computer, and its page says that it gets no more updates. If it is harmful, we don't remove its line but mark it as blocked, with the reason: Nesso turns the plugin off and tells the person why.
- **Plugins update by themselves.** Nesso asks only when the new version wants to read or write more than the person agreed to, as for a plugin in a folder; until they answer, the version from before keeps running.
- **Themes by others** follow the same path, and show in the same search, marked as themes and with their colors. Installing one asks nothing more, because it runs no code and reads nothing. It is then chosen where themes are today. `nesso plugin dev`, which now refuses them, loads one too, so that an agent can show it while writing it.
- **Without publishing,** a plugin is loaded from a folder with `nesso plugin dev`. A button for it in the settings can come later, for who doesn't use the terminal.
- **A plugin whose manifest can't be read** has no id, so the CLI can't say why its commands are missing, nor keep its name from an agent. To solve with the first plugins from others.

### Interface

The navbar stays as in the current Nesso. A plugin adds nothing to the Explorer. The API describes [views and sections](docs/plugins.md#views-and-sections) and [where commands appear](docs/plugins.md#files-and-questions).

**Sections:** still to build is reordering and hiding them, once there are at least two.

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

**Scenes** still need to look at what a command returns, expect that one is refused, choose what day it is, try a view as it is drawn for a picture, or show a theme. See the [limits on gestures](docs/plugins.md#scenes). Each comes when a plugin needs it.

If an agent can't write a plugin starting from `nesso help`, those texts get better.

### Sync through a folder

Cleanup remains for [shared folders](ARCHITECTURE.md#shared-folder).

- **What is deleted stays in the document's file and in the shared folder,** unseen, until there is a real cleanup, which has to know that every computer has read it.

### Backend

The server receives **encrypted** data and can't read it, so it can use neither the core's rules nor plugins. The declarations of plugin record types are synced with their records. Search and plugins always run on the device. Losing every device requires a **recovery key**.

**Proposal:**

- The server uses the merge of the shared folder. It starts as transport: authentication, devices, and exchange of operations. It shares only the message format; the device that receives the changes applies the rules and merges them, so offline always works.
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

Storage, plugins, and sync become crates only if needed. References: `anomalyco/rune`, and OpenCode Rune in `anomalyco/opencode` under `packages/desktop`.

### Documentation

At the next simplification of the whole repo, `ARCHITECTURE.md` gets shorter first, then is split:

- Take out what the code and tests already say, such as behavior told step by step. Rules, reasons, and accepted limits stay.
- Break up the points that hold several rules, and move what is out of place, such as Windows support, now under "Agents and the CLI".
- Only then move the stored formats and sync to a file of their own, such as `docs/sync.md`, so work on something else doesn't have to read them.

### Tests

Review the testing rules in [AGENTS.md](AGENTS.md#tests) if they prove unsustainable.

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

- [psychoscript#320](https://github.com/anomalyco/psychoscript/issues/320): [sandbox time limits](#risks).
- [rune#11659](https://github.com/anomalyco/rune/issues/11659): the rename field of `Tree` has an accessible name in English only. Fixed: at the next update, pass the translated text to `Tree::rename_label`.

The next update of Rune waits for the end of the release milestone, unless a fix matters to us before. On 2 January 2027 none of the 1,349 newer commits did, and so many changes at once could also bring new faults. To look at then: `El::key_layer` for the menu of text fields on Linux, the progress window of Setup on Windows, and its `before_remove` to take our folder out of PATH.
