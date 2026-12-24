# Nesso on Rune: plan

Where we want to go, and why. Current phase: **building milestone 1**. The image in the README, `.github/roadmap.svg`, shows it too: update both together.

How to read it: what is written here is decided, unless it is marked **Proposal**. The mark on a section covers all of it. When something is built, its description moves to [ARCHITECTURE.md](ARCHITECTURE.md), along with the reason when the choice isn't obvious. So this file gets shorter over time; past versions are in Git.

## 1. Goal

A modern, fast, customizable, and extensible learning app that covers the whole path: **source → excerpt → note → map → review**.

- It works locally and offline. After that come sync through a shared folder and a backend with basic authentication.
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

**Order**, for what is left:

1. What the maintainer missed while trying: the boxes and the border of a selected concept as in the current Nesso, renaming on the map.
2. Trying by hand what is listed below, then an installed app and the trial.

**To try by hand.** What needs gestures or a real window is merged after its tests and listed here. Remove each once tried.

- Cmd+C and Cmd+V on the same map: where the copies land, and pasting several times in a row.
- Moving the pointer along the projects beside the graph previews each one without a flicker, and moving it over the concepts lights up their projects in the panel.
- Hiding the panels on macOS: with the Explorer hidden, its button and the title of the center start after the system's buttons, also on leaving full screen, and the header still moves the window.
- On a system in Italian, the installed app opens in Italian, with the menu bar and the dialog to choose a file.

**Done when** the maintainer has tried it for some hours on real projects. If the old Nesso is still the one they go back to, we find out why before going on.

### Later

In this order for now, each defined when its turn comes:

2. **Review,** the second plugin. It comes before agents, so that they find an API that two very different plugins already use, and before Reading, because it is smaller and needs nothing uncertain such as PDF. It starts with the translations of plugins (see "Languages"), before a second one adds its own texts, and with the way views are written (see "Writing a view"), so that Review doesn't have to be rewritten.
3. **Agents,** in this order:
   1. CLI and permissions.
   2. The Export and Import plugins (see "Export and import"). They are small, and try the permissions and the commands of plugins before agents use them.
   3. Settings: appearance, active plugins, backups, and the agents connected, with their permissions.
   4. Themes as plugins, and the ready-made relation types.
   5. Commands for writing plugins.
   6. MCP.
4. **Reading:** PDF, sources, excerpts.
5. **Sync through a folder.** It comes before the release because the current Nesso has it, and whoever moves to this app would lose it.
6. **Release:** installing external plugins, publishing, Windows and Linux, updates.
7. **Backend:** sign-in and encrypted sync.

### Technical trials

Each one opens the milestone that needs its answer. If it fails, we stop and revisit the decision behind it.

- **CLI** (3). Plugin commands run without a window, and an agent creates, tests, and fixes a plugin without help.
- **PDF** (4). Try `reader-rune-view` from `anomalyco/darkline` (MIT or Apache 2.0): a viewer that embeds in Rune, with text selection. It uses a different Rune revision from ours. Succeeds if a saved passage is found again after reopening.
- **Windows and Linux** (6). On Windows, a program with a window doesn't normally write to the terminal: check whether `nesso` needs a small second executable there. The storage locks the data folder, and waits until it is on disk, by opening it as a file: Windows normally refuses, so the document probably won't open there until that is changed. New ids also rest on weaker random sources there: check whether they are enough. On Linux, check that commands run on a machine without a display. There other users may also be able to read the data folder, which on macOS they can't: create it readable only by its owner. On Linux Rune has no native menus, so right-clicking in a note opens nothing until we show its menu with ours, through `Menu::from_popup_menu`.

## 3. Design

### Levels

| Level | Question | Contains |
|---|---|---|
| Plugin | What do you do with it? | maps, reading, review, import/export, themes |
| Host | Where is it saved, who connects? | storage, network, commands, plugin runtime, sync |
| Core | What is valid? | records, operations, undo, references, permissions |

- The **host** opens no window, but it links Rune, because the part of `rune-psychoscript` that runs scripts requires it.
- **One program**, `nesso`, sits on the host. Started without a command it opens the window, with panels, note editor, and PDF; otherwise it is the CLI, MCP included. A separate CLI would be no lighter, since running plugins requires Rune.
- The backend is not a host: it can't read the data, so it can use neither the core's rules nor plugins.

### Data

**Projects**

- Whether a project is pinned is data, so it syncs.
- The command of the import, for the CLI and agents, comes with the CLI, on top of the same two functions the window uses.

**Relation types**

Always write "record type" in full: **relation types**, such as "causes", are content chosen by the person studying. How to merge two identical relations created on separate devices is decided with sync.

**Ready-made types** are a list inside the app, which grows over time, and not plugins as in the current Nesso: one vocabulary has been enough. It starts from the nine names the import already knows. The list of types suggests their names, and one enters the document only when a relation uses it, as when typing a new name. One already there in another language isn't suggested again.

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

- **A command that needs the window**, such as selecting a concept or opening a note, declares it and returns a clear error without one. All others work without a window.

The interface shows "Rename" and "Pin", though both run `project.update`. Until agents have permissions (see "Agents"), only a person can run the commands of plugins.

### Plugins

Bundled plugins use the same API as everyone else's, with no private access. What they lack is added to the API for all plugins.

Each plugin's details are decided when that plugin is designed. The API can change until others start writing plugins, when this app replaces the current Nesso.

**API**

Agents and sync will write operations in the same shape as `apply`.

- There is no `watch`.
- View state, such as the current card of a review, stays in the plugin. For an animation the plugin uses a timer, which also causes a redraw.
- The rows of a `ui.virtualList` can't read the document yet. The first plugin with a long list adds it, with the `around_read` of `rune-psychoscript`.
- Files, images, notifications, and network are capabilities to declare, added when a plugin really uses them.
- No API for device state, such as zoom, until a plugin needs to keep it. To revisit if it annoys, during the trial, that a map always opens showing everything.

**Dependencies**

Plugins depend on each other's record types, never on each other's code. At first they share only data.

- Each record type has one owner, the only one who changes and migrates it. Other plugins can at most read it; today they can't.
- A dependency can be optional: without it, the plugin works with fewer features.
- If a required one is missing, Nesso doesn't enable the plugin and says what to install.

Built when a plugin first reads another's data, probably with Reading and Review. Until then it stays open what happens to a plugin when the owner changes the format of the data it reads.

**Manifest**

Still to add to the one in `ARCHITECTURE.md`; until they work, declaring them is an error:

```json
"uses": { "reading.excerpt": { "version": 1, "optional": true } }
```

- TypeScript types are generated from the declared fields, which the core checks.
- The id never changes after publishing, because it ends up in saved data.

**Relations on the map**

How they work is in `ARCHITECTURE.md`; still to build:

- Dragging stays under 16.7 ms a frame in a release build with 200 concepts and their relations.

- **The dot of a box:** when exactly the concepts of a box are selected, it has a dot as a concept does. Dragging it to a concept connects each of them to it, and to an empty spot creates a concept connected to all. The dot of a concept dropped on a box connects it to each of its concepts. Always one undo step.

**Controls of the map**

- **Renaming on the map:** a double click on a concept, or Enter with one selected, opens a field in its place, which follows the map as it moves and zooms. Without it, a concept can't be renamed while the right panel is hidden. The field belongs to the app, and `ui.scene` gives plugins a way to open it: they can't draw one, because it has to keep its cursor and text.
- **As in the current Nesso:** a selected concept has a thin border with a soft halo, and a box is see-through with a dashed border.
- **Cmd+B, Cmd+I, and Cmd+Shift+X** for the style of the selected concepts, as today, once plugins can declare shortcuts with Cmd.
- **In the header,** a plugin has only the tab of its view, so it doesn't compete for room with the buttons there.
- No lock for the map, which the current Nesso has.

**Writing a view**

Plugins are written in TypeScript with JSX, and import only from `nesso`. A sketch:

```tsx
import nesso, { Button, Column, Text } from "nesso";

export const views = {
  quiz: (view, { project }) => (
    <Column gap={8}>
      <Text size="title">{nesso.get(project, ["name"]).fields.name}</Text>
      <Button onPress={() => nesso.run("quiz.start", { project })}>Start</Button>
    </Column>
  ),
};
```

- **No build step, no React:** `rune-psychoscript` reads `.tsx` files as they are, and its errors give the line in them. It removes the types without checking them, and refuses the TypeScript that needs a compiler, such as `enum`. Checking types takes an editor or `tsc`, with the types that Nesso provides.
- **The components are ours,** also for layout and text, and never those of `@rune/ui`: Rune is at 0.0.1, and a change there would break plugins with our API unchanged. Their look comes from the theme.
- We offer those that Maps and Review use, and add one when a plugin needs it, because each has to be kept for a long time.
- **TSX is the form of the examples, the guide, and new plugins,** rather than JSX: types tell an agent what each function and component takes, and `tsc`, where there is one, finds mistakes before the code runs. Plain JavaScript keeps working.

**Languages**

Choosing the language by hand comes with the settings, and Chinese, which the current Nesso has, later.

Each plugin brings its own translations. A text is written in the same way in the manifest and in the code, either plain or by language, with English required, which also shows where a translation is missing:

- In the manifest: `"label": { "en": "Review", "it": "Ripasso" }`.
- In the code: `nesso.text({ en: "Start", it: "Inizia" })` gives the one to show, and a view is drawn again when the language changes. There are no files of messages or keys to keep aligned.

How plugins write dates and durations, such as "in 3 days", is decided with Review, the first that shows them.

**Export and import**

Two plugins with only commands, as in the current Nesso, in the "…" menu of the right panel:

- **Export** saves the open project, with its map, or the whole graph, as JSON or as a PNG image. It needs two new capabilities: saving a file the person chooses, and making an image of a view.
- **Import** reads an exported JSON file and adds what it holds, always as a copy with new ids. It isn't the import from the current Nesso, which is part of the app and is deleted after the move.

To decide when they are designed: the JSON-LD format, which is a contract (see "Compatibility"), and whether Rune can make a sharp image of a view from the open app.

**Themes**

A theme is only data, without code, as in the current Nesso: it declares its light and dark colors. The one in use is chosen in the settings.

**Review**

As in the current Nesso: recall a concept from its name and the types of its relations, reveal its note and connections, and rate it from 1 to 4. The dates come from FSRS-7, as today, aiming at a 90% chance of recalling. At first it reviews only concepts, those of the open project; a concept in several projects has one date. Relations and excerpts, and a review across all projects, can come later.

- **The overview** shows how many concepts there are to review and how many a round has, then the concepts: due, new, and later. "Later" starts closed, with its count, because it can be long. Below are those that aren't reviewed, so that one missing isn't a surprise. No statistics at first.
- **The end of a round** is the overview again, with a summary above it: how many were reviewed, and which were forgotten at first.
- **A round** has at most 20 concepts, first those that are due, from the oldest, then new ones, at most 10. Another round can start right after. Today a round holds everything, with the new ones first, so a first one can be of 80. The two numbers are fixed, with no setting.
- **The question** shows the name and the types of the relations, with a "?" for each concept to recall. The answer puts the names in their place and adds the note. Under each rating is when the concept comes back.
- **"Again" brings the concept back at the end of the round,** until it is recalled. Today it only comes back in a later one.
- **Undo takes back a rating** and shows its concept again, as with any other change, so there is no separate "Undo rating". What is left of a round follows from the ratings in the document.
- **The right panel doesn't give the answer away:** starting a round, or moving to the next concept, clears the selection. After the answer, a click on the name selects the concept, to correct its note right away.
- **Only concepts with a note or a relation in the project:** the others have nothing to compare the answer with.
- **Only the ratings are saved,** as records with the concept, the date, and the rating. The next date and the state of the memory are calculated from them, so they can't disagree, undoing a rating removes one record, and reviews made on two computers add up when they sync. A later FSRS, or one fitted to the person, finds the whole history. Calculating 500 concepts with 10 ratings each took about 20 ms on an M4 Pro.
- **FSRS-7 is written in the plugin,** from its published formulas and default weights: about 40 lines. The library of the current Nesso, `ts-fsrs`, doesn't start in PsychoScript, which has no `Symbol()`. A test compares some sequences of ratings with the results of the library.
- **The import** will bring the ratings of the current Nesso, as it does with the data of Maps: a backup already holds them, the last 20 of each concept. It has to come in the same import as the concepts, because they get new ids.

**Examples of other plugin records**

**Proposal.** Decided when each plugin is designed.

| Plugin | Record type | Contents |
|---|---|---|
| Reading | source: the material you study, such as a PDF or a web page | title, address or file |
| Reading | project source | source, project |
| Reading | excerpt: a passage you highlight in a source | source, text, location in the source |
| Review | answer | concept, date, rating |

**Publishing**

A normal `npm publish` from the author's account, with no registry or package manager of our own. Nesso finds plugins through the `nesso-plugin` keyword, as today, and downloads them itself, so whoever uses it doesn't need npm.

- **Only npm, not GitHub too:** a published version never changes there, and two sources would double installing, updating, and checking.
- **No list of approved plugins** at first: every plugin would wait for us, and the sandbox already limits what one can do. We add it if harmful plugins appear.
- **Without publishing,** a plugin is loaded from a folder, by a person or by an agent, once a person confirms. This comes with the commands for writing plugins.

### Interface

The navbar stays as in the current Nesso. Neither it nor the Explorer is extensible, apart from view tabs. A plugin extends the window in two places:

- **View:** fills the central content. Still to build is a tab for each in the navbar, once there are two. A view's controls live in the view.
- **Section:** a block in the right panel. Still to build is reordering and hiding them, once there are at least two.

**Settings** is a dialog. It takes the light and dark switch from the bottom of the Explorer, and adds going back to following the system.

What the person chooses there, such as the theme, shortcuts, active plugins, and language, goes in `settings.json`, which stays on this computer and is included in the backup. `window.json` keeps only how the window was left. They are apart because losing the width of a panel doesn't matter, while losing one's shortcuts does: if `settings.json` can't be read, Nesso says so and never overwrites it. It is a file and not part of the database so that it can be read before the document opens, even a damaged one, and corrected by hand. It arrives with the dialog, and takes the theme from `window.json`.

**Backups in the settings:** restoring any of the backups, also when the document opens, after saving the current one; saving a copy anywhere; and choosing the folder they go in, for example on another disk.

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

Selecting concepts and relations, also several, is in `ARCHITECTURE.md`; still to build:

- **What:** also the records a plugin makes selectable, such as an excerpt or a source. Not groups, nor internal records such as nodes and answers.
- **How:** also a command.
- **Switching view** keeps it.
- Selecting doesn't move the view: "show on map" is a separate command.
- Text highlighted with the cursor is not a selection: the excerpt is, once created.

**First launch**

- The navbar appears once there is something to show.
- **No guided introduction:** one short hint appears on the map when it helps. Those for the first concept and for connecting two are there. The current Nesso has a four-step introduction with an example graph; hints are less to build and leave no example to delete. We add one only if people get stuck with the hints alone.

### Components

Still to build:

- **The other components we use**, re-exported from Rune Kit, plus the few it lacks. They arrive when a screen needs them. We adapt them first through the theme, and with our own code only where that isn't enough.
- **The same components for plugins**, besides `ui.color` and `ui.button`, which has only an icon: `@rune/ui` has only boxes and text, so each plugin would otherwise draw its own button. Each arrives when a plugin needs it, but before others start writing plugins there are at least a button with text, a text field, a checkbox, and a menu: a plugin can draw other controls by itself, but not a text field, which has to keep its cursor and text. By then a wrong kind of value is always an error: today a function given as a value, or an `onChange` that isn't one, counts as missing.
- **A web gallery**, perhaps, as a catalog for plugin authors.

| Rule | Checked by |
|---|---|
| Plugins take colors only from the theme, except those the person chose, which are data | `nesso plugin check` |
| Plugins don't build their own controls | `nesso plugin check` only warns, since plugins need clicks and drags |
| One component per purpose; differences are named variants, not free styling | review |
| What appears in two places moves to `crates/ui` | review |

### Agents

- The **CLI** is the main entry point: JSON output, composable, natural for plugin authors. **MCP** is a thin adapter (`nesso mcp`) for clients without a terminal, such as Claude Desktop and ChatGPT.
- The first time an agent connects, the person gives it one of two **permissions**, and can change or revoke it in the settings: **read** the whole document, or **read and edit**, which includes the commands of the plugins installed. Within them it works without confirmation; every change carries its name and can be undone.
- Not by record type, as for plugins: a plugin declares the little it needs, while an agent is asked for something different each time. The request says that the agent sees everything, and that what it reads can reach the service it runs on. Leaving out single projects can come later.
- Without a window only agents already allowed can work. A new one gets an error that says to open Nesso.
- Installing a plugin, widening permissions, and publishing always need a person's confirmation.
- Limit: a program running under the user's account can still read Nesso's files. Permissions prevent mistakes and abuse through Nesso, not a hostile program.

**One API for plugins and agents.** An agent writes small scripts with the same `nesso.list`, `nesso.apply`, and `nesso.run` as plugins, instead of making many calls. There is one API to learn and keep stable, a script is one undo step, and one that works can become the command of a plugin. MCP then needs very few tools: run a script, read the documentation, work on a plugin. For simple things the CLI also runs commands directly, such as `nesso concept create`.

**Trying a plugin while it is written.** `nesso plugin dev` loads it from its folder in the Nesso that is open, on the real document, and reloads it on every save, so the person tries it while the agent writes it.

- The person confirms the first time, seeing what the plugin can read and write. Reloading doesn't ask again, unless it wants more.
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

Five contracts can't change freely from when this app replaces the current Nesso, after milestone 6. From then on every format change converts the data already written. Until then a change can make a document unreadable: the current Nesso stays the main one, and its backup is imported again.

| Contract | Used by | Version |
|---|---|---|
| Data | everyone | one per record type |
| Operations | app, plugins, CLI, MCP, sync | with the format |
| Commands | palette, CLI, MCP | with the API |
| Plugin API and manifest | plugins | `major.minor`, as today |
| JSON-LD format | import, export, backup | its own, with migrations |

Declare the plugin API 1.0 only when Maps, Reading, and Review all work on it.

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
| A release workflow for macOS, started by a `v*` tag: `rune bundle` signs the app and has Apple approve it. Updates wait for milestone 6 | after the trial, if we go on |
| A skill for writing plugins, for our agents and external ones. Other topics become skills, loaded only when needed, instead of making `AGENTS.md` longer | milestone 3 |
| `retro`, a skill that looks at past sessions for repeated corrections | when there are enough sessions to learn from |
| `SECURITY.md` | before giving the app to anyone |
| `CHANGELOG.md`, the release process, and a `release` skill | with the release workflow |

## 5. Postponed and risks

### Postponed

- **Search inside notes.**
- **A row of formatting buttons above the note**, and **pasting from the web with its formatting**. At first the note editor has only Markdown and shortcuts, and pastes plain text.
- **Images, tables, formulas, and code blocks in notes.** They show as they are written, as in the current Nesso.
- **Heavy views:** a view is always drawn in full, as at every frame of a drag (times in `ARCHITECTURE.md`). If a real one is slow, use Rune's `view.Memo`, similar to React's `useMemo`. To check during the trial, on real maps and on a slower computer.
- **Replacing the current Nesso:** how its users move to this one, such as whether its own update installs this app, is decided at the end of milestone 6, when this app can take its place. The backend comes after. The import and its dialog are deleted a few months after that; whoever comes later can import with an earlier version and then update.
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
