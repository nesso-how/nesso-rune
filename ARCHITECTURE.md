# Architecture

What exists today that the code doesn't show: rules, contracts, and the reasons for choices that aren't obvious. How the interface behaves is in its code, tests, and scenes. What is still to build is in [PLAN.md](PLAN.md), and the plugin API in [docs/plugins.md](docs/plugins.md). Each plugin has its own: [Maps](plugins/maps/README.md), [Review](plugins/review/README.md), [Export](plugins/export/README.md), and [Import](plugins/import/README.md).

## Core

`crates/core` answers one question: what is valid? It receives operations and answers with the new data or an error. Something belongs here only if plugins that don't know each other must agree on what it means, or if a plugin's mistake could damage other plugins' data or security.

It never uses Rune, files, the network, the clock, or randomness: callers pass in times and ids. Two checks hold this:

- The crate is `no_std`, so the compiler refuses all of `std` that touches the outside. A list of forbidden functions in `clippy.toml` would always miss some. It also rules out `HashMap`, whose order is random: the core uses `BTreeMap`, which took about 33 ms instead of 19 to open 30,000 records, before they had marks.
- `crates/core/deny.toml` allows no dependency at all, Rune included. `proptest` is used by tests only.

### Data

Concepts, relations, and relation types are the common language of plugins: without them Nesso would be a generic database and every plugin would invent its own concepts. Projects say what you are working on, groups organize them in the Explorer, and memberships say which concepts are in each project. `nesso help run` lists the fields from the [core declarations](crates/core/src/document.rs). The core gives plugin records the same guarantees without knowing what they mean.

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

- A plugin declares its own record types in its [manifest](docs/plugins.md#manifest).
- A document opens with the declarations saved beside its records, so no type is ever unknown, even when its plugin isn't installed: when a concept is deleted, only the declaration says whether a record pointing to it goes too.
- Every record carries the version of its type. The core refuses to open one with another version, so no format change goes unnoticed.
- A declaration can be replaced only while it has no records, so while writing a plugin its version doesn't have to change at every attempt. Undo and redo steps that would bring back records of the old one are dropped.
- Opening fails on the first record that isn't valid and says which, instead of dropping it.

### Operations

Data changes only through `Document::transaction`, which makes one undo step of one or more batches of `create`, `update`, `delete`, and `accept`, apart from what arrives from [other computers](#several-computers):

- A batch passes in full or not at all. References and the rules about relations are checked once it is complete, so its operations can create a record before the one it points to.
- Each batch sees those before it. If the caller gives up, for example because one was refused, the document goes back to how it was, redo included.
- Only the given fields change, so changes to different fields merge.
- Deleting a record that the same batch already took away is not an error: a concept and its relations can be deleted together, in any order.
- Each undo step has an author, person, plugin, or agent, and the name of its command. The host sets the author, so nobody can claim to be someone else.
- What changes nothing leaves no undo step, and any change drops redo.
- A change can carry a `Visit`, made anew each time a person enters a field that is saved as they write. It joins the last step if that is of the same visit, author, and command, so whatever comes in between, such as an agent's change, stays a step of its own. If the visit ends up changing nothing, its step goes.
- Changing, undoing, and redoing tell the ids of every record they touched, also through references, or whose marks alone they changed: the host saves those. After a change that joins, they are those of that change only.
- For each record type, a count grows when a record is created or deleted, and one per field when that field changes, also through undo and redo. So a view knows when to redraw.

**Permissions** are the record types a caller can read and write, not single changes: whoever can rename a concept can also delete it. Writing includes reading, because the answer to a change already tells something about what is there, such as an identical relation. A batch needs them for the records its operations name; what a deletion takes with it through references is always allowed, whatever its type. An agent instead reads every type, those declared later too, and writes all or none: a plugin declares the little it needs, while an agent is asked for something different each time.

**Errors** have a stable code, in `ErrorCode`, and a message that says how to fix the problem: agents read them too. Invalid input never panics.

### Several computers

Beside the records, a document keeps what was written in them, each value with its mark, `Marked`. `Document::merge` joins that of another computer, and the records follow from the result by rules equal everywhere, so computers that have read the same are equal. Tests compare random histories of up to four with a second calculation, written without the core's functions.

- **A mark is a time and a computer,** one per transaction, and the later wins. The time is that of the clock or, if higher, the highest seen plus one, so what is written after seeing something comes later even with a wrong clock.
- **Both ends of a relation are marked together,** or a merge could join a concept to itself.
- **A deletion counts only for what its author had seen.** So it keeps up to when that was for each computer: with one time for the whole record, trials lost work. A record is there if it was changed without having seen its deletion, or if one that needs it was. One gap is left: if both computers move the same relation, and both delete a concept that one of them moved it away from, the later move can put it back on that concept, and it goes with it.
- **What falls with a deletion isn't recorded.** A record that needs one that isn't there is hidden, an optional reference to it is empty, and of identical relations only the one with the lowest id shows. So everything comes back with what it hung from. After a local change the core marks also what would otherwise reappear by itself, such as an identical relation that was hidden.
- **An id belongs for ever to the type that had it first,** also once deleted. Two computers that give one id to two types refuse each other's changes, which with random ids doesn't happen.
- **A note keeps every version that no later one has seen,** and shows them merged by line. The text from before the two isn't kept, so a line changed or deleted on one side only can come back. Text fields of plugins follow the later mark, like any other.
- **`Record::originals` has what each computer wrote,** until an `accept`, from any of them, that had seen it all. Only the latest 10 are kept, and none once one accept covers those: the note itself has every line. Writing the note again doesn't clear it, or fixing the first place would hide the others. Two accepts aren't added together: nobody may have seen two of the texts next to each other. Equal texts need none.
- **A new declaration deletes for good the records of its type that were hidden,** and keeps only their deletion: the new fields may not allow their values, and without the deletion another computer would bring them back. What only they kept in the document is marked as changed, so it stays.
- **What is dated over a year ahead is refused,** because every later mark would have to be later still, and also what the computer that wrote it adds once its clock is right, until it [writes it again](#shared-folder). A computer's own saved marks aren't checked, or a clock once wrong would keep its document from opening.
- **`Document::hand_over` gives what a computer wrote after a time to a new id,** as if it had always been of that one. It is the way out when two copies wrote as one computer. After a clock far ahead it also gives those marks the first dates after all the rest, in the same order: nothing else changes date, so a change that another computer hasn't sent yet still wins as it should. If two computers were ahead, a deletion that one of them hadn't sent can come back, or an old value win over a newer one.
- **What one computer sends must arrive in order,** unless it is all that it has: `seen` says that nothing before is missing. `Marked::since` gives what is new, with the whole note, or it would say that what the other versions replaced is gone.
- **A merge passes in full or not at all,** and makes no undo step. It drops the steps up to the last one that touches a record it changed. An undo that it made invalid in another way, such as one of a concept that now has a relation from elsewhere, changes nothing, says why, and goes with those before it.
- **The cost is in proportion to the change,** also with 68,000 records: about a hundredth of a millisecond for a common change, and about 15 milliseconds for a merge of 1,000. Two versions of a note are compared line by line, each with each, only up to a million pairs, about 4 milliseconds. Above that, all from the first difference to the last goes in from both, the newer first, so the lines in between that nobody changed are there twice too.

## Host

`crates/host` is a library for everything Nesso does without a window.

### Commands

Whoever changes a document does it with a command, apart from importing, through `Storage::run`, or `Storage::transaction` for several as one undo step. `commands()` lists them with their readable names and parameters.

- They are few and general: less code, and less for an agent to learn. The cost is that undo says "update project", not "rename project".
- The record's fields come from the core's declarations, so the two can't drift apart.
- The commands of a `Storage::transaction` all pass or none does, even if the caller ignores an error, and nothing goes to disk before the last one.
- A command never asks for confirmation; the interface does, before running it.
- **New ids** come from the system's randomness through `rune-rand`. The caller can also choose the id, to know it beforehand.
- **Order:** a move normally changes one record, with a number between its neighbors. The others are numbered again only when none is left there.
- **`delete-orphans`**, which also deletes the concepts that are in no other project, is off unless given, so forgetting it loses nothing.
- **A relation's `type` is a name:** it reuses the type with that name, whatever the spaces around it and the case, or creates it. The id of a new one is made from the name in lowercase, by scripts too, so the same type made on two computers is one record; it is random if a type that has another name now took that id. No command renames or deletes a type. Giving a name needs permission to read relation types, or the answer would tell which ones exist.
- **Names have a limit in the commands,** and not in the core: a longer one can come from an import, and a document that has it is valid. A command accepts it only if a record of that type already has it, so it can be saved as it is and copied, but any change must respect the limit. A plugin that creates a concept with `apply` runs no command, so nothing checks its name.
- **Undo and redo:** a person can do it to any change; an agent or a plugin only to its own, so it can't take back by mistake what a person has just done. Permissions wouldn't be enough: deleting a concept also takes records of plugins the agent can't write, and it couldn't undo that. For the same reason only who can edit everything can undo.

Errors are like the core's, with more codes, all in the host's `ErrorCode`. They are in English, because the host doesn't know the language of the window.

### Plugins

`Plugins` holds the plugins that are enabled, and [docs/plugins.md](docs/plugins.md) says what one can do. The reasons behind it:

- **It is apart from `Storage`** because a script stays on the thread that started it, while a document is opened and closed on another.
- **Scripts run on the window's thread,** because Rune builds the interface there and a view gives it elements directly. So a slow plugin delays the window, by 250 ms of its own code at most, except in the cases listed in the risks of `PLAN.md`.
- **A command with a file has 5 seconds and 256 MB,** because a large document takes longer than 250 ms to go through, and Import holds it several times at once, as text and as records: a file of 15 MB, about the largest that Export can make, needs up to 143 MB. The window waits meanwhile, but only for something that a person or an agent asked for, while a view is drawn at any change. In Rune the limits are of a whole script, so the command runs in a copy of the plugin, and nothing else can get the wider ones.
- **What a view read is counted by record type and field,** not by record, which is simpler and never misses a change.
- **The commands of an event start once it is over,** because the script can't run one while it is running. Each still has only the permissions it would have on its own.
- **After a failure the script starts again,** because its variables can be wrong. If an event fails nothing else stops, because a script doesn't say which of its views the event came from.
- **Permission for all record types isn't that of a person.** It is `Types::All` inside `Permissions::Only`, so what only who can edit everything may do, such as undoing or running a plugin's command, stays refused.
- **What is personal is in the manifests and not in the document,** because it isn't needed to keep the data valid. So of a type whose plugin isn't there, or doesn't start, nobody knows, and it counts as personal: leaving out too much can be corrected, giving away too much can't.
- **A plugin that is off runs no code, but its types are declared,** or an export would leave out its data without saying so, and an import would refuse it.
- **Files pass through Nesso as text:** `Command::dialogs` says what the window has to ask, `cli.rs` reads the path in the terminal, before asking the window, and a plugin sees neither. A picture never reaches a plugin: the command gives only its name, and the window draws what is already on screen, so it takes no permission.
- **Export and Import** describe [the JSON file](plugins/export/README.md#the-json-file) and [how ids are assigned on import](plugins/import/README.md).
- **The elements of Rune are refused** to every plugin: Rune is at 0.0.1, and a change there would break plugins with our API unchanged. `register` puts in the place of `@rune/ui`, where TSX tags are looked up too, one that only fails, and gives the real one to `entry.js` alone. It happens when an element is used, because Rune has no way to refuse the `require` itself.
- The storage lends the document to the script only for a call. If something held it longer, the next change would have to copy it all; it panics instead, so that a test finds it.

### Agents and the CLI

`nesso help` explains the CLI in short, and `nesso help run` has the rest, which agents need. `cli::run` has the open window do what was typed, or does it itself when there is none, so no service is always on. The reasons behind it:

- **From the terminal nobody counts as the person,** because a command doesn't show who wrote it. Whoever gives no name with `--as` is "Terminal", which needs a permission too, so an agent that forgets its name can't act as the person. There is no secret for each agent: it would be in a file that other programs of the user can read as well.
- **A name is in lowercase,** so no two differ by their case alone, and can't be one that could be taken for the person, for "Terminal", or for a plugin.
- **Permissions** are in `settings.json`, as `{ "agents": { "claude": "read", "Terminal": "edit" } }`, only on this computer. They are read again at each command, and before the document is opened, so who has none leaves no trace, and a change in the settings counts from the next command. A mistake elsewhere in the file never keeps the person from taking one away. If the file can't be read, Nesso says so and never overwrites it. No error names that file to an agent, which could otherwise give itself a permission: it says to ask the person.
- **With the window closed an agent can only read,** even one that can edit: undo steps are only in memory, so nobody could undo its changes. It gets `window-closed`, which says to ask the person to open Nesso. `only_reading`, in `cli.rs`, is the only place that knows this rule.
- **The window asks the person once for each agent,** the first time it runs anything: refuse it, let it only read, or let it edit as well. The command waits a minute, then fails and says to ask the person to answer in Nesso: the request stays, and the answer counts from the next try. An agent refused can't ask again until Nesso is reopened, and meanwhile the settings show it, to let it in all the same. The other two answers last. When an agent that can only read tries to change something, the window asks whether it can edit too, with the same phases, and a refusal leaves it what it had. The command for which the person has just chosen "Read only" fails instead, or they would be asked twice in a row. The settings change the permissions, or forget the agent, so that Nesso asks again. `agents.rs`, in the app, has these phases, also for the settings, and writes one choice at a time for each agent: otherwise a permission just taken away could come back with an answer written later.
- **`nesso` in the terminal is a link** in `/usr/local/bin`, which `cli/link.rs` makes: macOS has that folder on everyone's `PATH`, while one in the home would mean changing the files of the person's shell. If only an administrator can write there, macOS asks for the password. Nesso replaces or removes only a link to a Nesso app or to the program that runs, and the step that writes, which can come long after the person pressed the button, looks again. With data in another folder, the link goes in `bin` beside them, so no trial reaches the real one.
- **The window answers a change only once it is on disk,** like the CLI by itself. If it can't be saved, the answer says that it was made, or the agent would make it twice.
- **What the person is writing stays** when an agent changes something: `Nesso::show_changes` keeps unsaved text for the same selected record, and it wins over the agent's.
- **A plugin's command keeps the plugin's permissions,** which could be wider than those of who runs it, so it takes an agent that can edit everything. The author is then the agent, which can so undo it.
- **One API for plugins and agents.** A script has the same `nesso` as plugins, runs in the same sandbox with the same limits, and is one undo step. So there is one API to learn and keep stable, an agent doesn't need many calls, and a script that works can become the command of a plugin. On 2,000 concepts, reading all and changing 500 takes about 7 ms of the 250.
- **Two commands read:** `project.list` gives project names and ids; `project.show` gives a project's name, its concepts with names and ids, and readable relation text with relation ids. Anything else is read by scripts, which give back only what is needed, where a full list would make an agent read hundreds of notes.
- **`nesso window` says what the person has open and selected,** or an agent would look for it in the files of the app. It isn't one of the commands, because those are about the document, while this is only in the window: closed, it answers `window-closed`.
- **The words of a command are read by whoever has the document open,** because only it knows the parameters of the plugins. For the same reason no plugin can be called like a command of the CLI, nor have a parameter called `as`.
- **Importing from the previous Nesso** stays in the window: a person does it, once.

**Commands for writing a plugin.** `nesso help plugin` explains them, and is where an agent starts. There is no skill, which would be a second copy to install and keep up to date.

- **They never know where the document is:** `cli.rs` answers them before asking for the folder. A scene runs in a document of its own, in a temporary folder deleted when it ends, which stays only if the command is interrupted.
- **A scene runs in the real window,** drawn without a screen, and not in a model of it, so it finds what a person would. The host reads the folder and gives the answer, and `trial.rs` in the app runs one scene, because only it has the window. Rune's `--script` and `--snap` don't do for this: they name elements by internal keys, check nothing, and aren't in a release build.
- **The functions of a scene are not commands of the plugin,** but a script beside it with every permission, so a plugin needs no wider ones to be tried.
- **A plugin tried takes the place of the bundled one** with the same id, so a copy of one can be tried.

**`nesso plugin dev`** loads a plugin from its folder in the open window, on the real document, so the person tries it while an agent writes it. It takes an agent that can edit, and the person's agreement.

- **Each call reads the folder once.** Nothing watches it, or a plugin would be loaded half written. If the new version can't be loaded, the one from before stays.
- **The person agrees to a folder and to what the plugin can read and write,** kept in `settings.json`: `{ "plugins": { "study-plan": { "folder": "/full/path", "read": ["concept"], "write": [] } } }`, with `"all"` in place of a list for every type, and `"on": false` if it is off. So the agent can then change the code without asking, within that. `Agreed::check` compares it with the very files being enabled, also when Nesso opens: one that wants more isn't enabled, and the next `dev` asks. The plugin's own types are never asked about.
- **What is agreed to is what is on screen.** If the plugin wants more while the question is there, that waits for a question of its own.
- **The folder is the real one,** without links, so if its path later leads elsewhere it is another. A label or a path that is too long, or has one of the characters that `is_line` knows to be unseen or to turn the text around, is refused, so it can't hide the rest of the question. A label can have the few that some scripts and emoji need, and nothing keeps it from looking like that of another plugin.
- **An entry with any mistake counts as off,** and gives nothing.
- **A refusal lasts until Nesso is reopened,** as for an agent, whose phases in `agents.rs` it shares.
- **The host reads the folder by itself,** and not with Rune's `Sources::from_dir`, which never ends if two links go round. It also stops at a size that no plugin has, for who passes their home by mistake. The folder is read off the UI thread, and what was read is kept, so a change of language or a switch doesn't read it again.
- **Records of an old format** block the new one, as in any document. The error has the agent ask the person before deleting them. Once the new format is declared, undo and redo lose the steps up to the last one that touched those records, also the person's own older ones: a step can't be skipped.

**On Windows**, Nesso supports Windows 11 x64, version 24H2 or later. Older x64 versions are untested and may work, but show a console when launched from File Explorer. One MSVC executable, `nesso.exe`, serves the window and terminal. It keeps the console subsystem so a shell waits for it (also without arguments) and Ctrl+C reaches it. The `detached` manifest policy lets it open without a console from File Explorer.

Settings → Agents adds the registered Setup folder to the current user's `Path`. It keeps the registry type and the other entries as written, then tells Windows that the environment changed. Remove it there before uninstalling: Rune Setup doesn't manage `Path`, and has no hook that runs after a successful uninstall.

**On Linux**, Nesso supports x64 with glibc 2.35 or later: that of `ubuntu-22.04`, where `release.yml` builds it. `scripts/install.sh` is a file of each release, so it always matches the program it downloads. It doesn't check a digest, which would come from the same place as the script and prove nothing more than HTTPS does. Then the program installs itself, with `--install-linux`, and removes itself, with `--uninstall-linux`: Rune's options, to which `updates/linux.rs` adds the `nesso` command. Everything else there is named `nesso-next`, so that it doesn't take the place of the icon of the current Nesso. The `nesso` command does come before that of the current one, in `/usr/bin`, when `PATH` has `~/.local/bin` first, as it usually does.

**Between the terminal and the window** there is a local socket, `nesso.sock`, in the data folder. The terminal sends its arguments as a line of JSON and gets a line of `{ "ok": text }` or `{ "error": text }`, so it needn't wait for the socket to close. At EOF it still accepts complete JSON from an older window. Unix restricts the socket to its owner. On Windows it inherits the folder's permissions, private by default. A custom `NESSO_DATA` must be on local NTFS and readable and writable only by trusted accounts: reads expose the document and backups, and writing to the socket allows agent commands. The Windows socket path must fit in 107 UTF-8 bytes.

- Windows reads the reply without blocking the socket: a blocking read can miss a window closing before it answers.
- Whoever has the lock makes the socket, so there is never one of two windows. One left by a crash answers nobody, and the next window replaces it.
- Before a change the window sends a space. So if the connection ends with nothing at all, nothing was done and the terminal tries again by itself, or stops if its agent has no permission yet; after a space it can't know, and says to check first.
- While the document is in use and no window answers, both the terminal and a window that opens try again for ten seconds, through `when_free`: the other may be opening, closing, or running a command.
- A path longer than about 100 bytes can't be a socket. With such a `NESSO_DATA` the window works, but commands get `in-use` as long as it is open.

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

The document is read once from SQLite into memory, through `rusqlite` with SQLite bundled. A change goes to the core first; what it touched is then written by one background thread. Ordinary edits enqueue writes; terminal replies to changes wait for saving. The window runs restore and shared-folder operations on a background thread.

- The [marks](#several-computers) are saved for everyone, also who has one computer: there is one format to test, and what was written before a second computer comes can be joined too. A document opens by merging what was saved into an empty one, so the file can't hold what a merge would refuse, and what the core accepts in any other way must pass there too. With 68,000 records opening takes half a second, nearly all in the merge.
- There is no "Save" button. Each change is written in full or not at all, and those waiting share one transaction, with only the last version of each record: a queue empties quickly, and with a full disk a text that is too long can still be made shorter. A crash can lose the changes still waiting, normally only the last one, so it can leave part of an undo step made of many, such as a visit to a note.
- `Storage::open` receives the folder, the clock, and a function to call when saving starts or stops failing. It never chooses the folder itself, so tests never touch real data.
- A document has one owner, through a lock on its folder on Unix or on `nesso.lock` inside it on Windows. The lock file stays in place. SQLite's own lock isn't enough: it belongs to the file, which a restore replaces.
- `rusqlite` is used without its default features: they bring a dependency whose license `deny.toml` doesn't allow.

Settings, from a trial that killed the process, filled the disk, and pulled it out:

| Setting | Why |
|---|---|
| write-ahead log, `synchronous=FULL`, `fullfsync` | on macOS a plain `fsync` can lose or reorder writes in a power loss |
| exclusive lock | without it a disk that disappears can crash the app instead of returning an error |

### Files

The data folder is `nesso-rune`, in `~/Library/Application Support` on macOS and `~/.local/share` on Linux: the current Nesso already uses `nesso`. Windows uses `%USERPROFILE%\Nesso`, outside the install and the AppData a Store app loses on uninstall, with no migration. New folders there inherit the profile's permissions for the user, SYSTEM, and administrators; elsewhere only their owner can open them. In an existing folder, Nesso uses its own files and leaves unrelated files alone.

`NESSO_DATA` names another data folder, for example to try something without touching real data. Debug builds require it so they never open the real document by default. `previous_folder` finds backups to import: on Windows the old app uses `%APPDATA%\nesso`. With `NESSO_DATA` the import looks in `previous` inside that folder.

```
nesso.db                                      the document
nesso.db-wal                                  SQLite's log, while open or after a crash
backups/nesso-2026-12-22T091500Z.db           one a day, UTC
backups/nesso.part                            a copy in progress, never taken for a backup
nesso.part                                    the copy of a backup being restored
nesso-unreadable-2026-12-22T101500Z.db        set aside, with the files SQLite keeps next to it
nesso-unreadable-2026-12-22T101500Z-backups/  set aside by starting from empty
window.json                                   what the window remembers
settings.json                                 what the person chose
nesso.sock                                    where the open window takes commands
nesso.lock                                    holds the folder lock (Windows)
```

The format version is SQLite's `user_version`, now 2. It goes up when one of Nesso's record types is added or changes, because an older Nesso couldn't read it. So a document from another Nesso is recognized before reading it, instead of looking damaged. One of format 1, from before the marks, isn't converted: it stays as it is until the person starts from empty, which sets it aside. The tables:

| Table | Columns |
|---|---|
| `document`, one row | `id`, `computer`, `file` |
| `computers` | `id`, `seen` |
| `records` | `id`, `type`, `fields`, `changed`, `marks`, `deleted`, `restored`, `note`, `own` |
| `record_types`, only those of plugins | `name`, `version`, `fields`, `key` |
| `link`, one row | `folder`, `number`, `mark`, `next`, `sent`, `before` |
| `read` | `computer`, `number`, `name` |
| `waiting` | `type`, `version`, `fields`, `key`, `id`, `record` |

The last three are about the [shared folder](#shared-folder). All records share a table, so a new plugin doesn't change the format. The deleted and the hidden ones are there too. A declaration stays when its plugin is uninstalled: without it the core can't tell what to do with the records left behind.

**The columns of a record** after `type` are those of the core's `Marked`, as JSON, and `NULL` when there is nothing to say, as in most records. `own`, a number, is when this computer last wrote the record: its index finds what to send. A time by computer is an object, such as `{"5c1e0a9b7d24":1797930900000}`.

| Column | JSON |
|---|---|
| `changed`, `deleted`, `restored` | a time by computer |
| `marks` | `[[computer, time, [names of fields]], …]`: a field that isn't there has the latest mark of `changed`, so a record never edited has none |
| `note` | `[versions, replaced, accepted]`: the text by computer, `[time, text, [[computer, time, text], …]]` with its originals; a time by computer; and by computer `[time, a time by computer]` |

**Which computer** a document is open on is a random id, in `computer`. Two with one id could write different things with the same mark, and nobody could tell them apart. Before writing, Nesso compares the local identity in `file` with the file it opened and takes a new id if they differ. On Unix this is the file number and creation time, which stay the same on a move within one disk. On Windows it is a hash of the creation time, computer name, and canonical database path, so the file does not store the name or path. Moving the data folder, renaming the computer, or changing the hash implementation in Rust also gives a new id. Saving, SQLite's `VACUUM`, and a crash leave the identity as it was.

The identity stays local, and a copy made by Nesso has `file` empty. If the identity is unknown, the document takes a new id at every opening. Alone that only costs a row in `computers`; with a shared folder it costs [more](#shared-folder). This check cannot see contents overwritten by an older copy, a Windows replacement at the same path that keeps the creation time, or a whole disk put back as it was: that only [the shared folder](#shared-folder) can show.

`fields` of a record is a JSON object:

| Value | JSON |
|---|---|
| text, yes/no | `"Memory"`, `true` |
| number | `12.5`, or `5.0` when whole |
| date | `1797930900000`, whole milliseconds since 1970 UTC |
| reference | `{"@id":"…"}` |
| an optional field that was cleared | `null`, because that has a mark too; absent if it never had a value |

Only the declaration tells a date from a number. `serde_json` needs its `float_roundtrip` option: without it, about 7% of the decimal numbers tried came back slightly different.

A declaration is written as in a plugin's manifest, always in the shortest form:

```json
{ "x": "number", "membership": { "ref": "membership" }, "color": { "type": "text", "optional": true } }
```

`key` is a list of names, empty for a type without a key.

### When something goes wrong

- **A write fails:** the document goes on from memory. What is waiting stays in order and is tried again at the next change, or with `retry`. The caller is told why, and when that changes. `close` gives the document back if it can't write everything, instead of losing it. After a disk is disconnected, trying again doesn't work even once it is back: the document has to be opened again.
- **The document doesn't open:** nothing in it changes, not even a log left by a crash, which SQLite would normally move into the file on closing. An empty `-wal` can appear next to it, as can `nesso.lock` on Windows. Every opening checks the whole file, about 14 ms for 30,000 records, because a damaged index would otherwise show up only when every write fails.

| Error code | Meaning |
|---|---|
| `in-use` | open here or in another process, also after waiting ten seconds |
| `newer-format` | saved by a newer Nesso |
| `older-format` | saved by a Nesso from before the marks |
| `missing` | `nesso.db` is missing or empty, but its log or backups are there: opening an empty document would look like losing everything |
| `damaged` | something in the file isn't valid |
| `disk` | the system refused, for example for permissions: a backup wouldn't help |

### Backups

- One a day, keeping those of the latest seven days that have one: after opening, or after the first change of a new day if the app stays open. The day is the UTC one, which needs no time zones.
- If the document is the same as in the latest backup, no other is made, so days without changes don't push out older versions. The documents are compared, with what waits for a plugin, not the files, which differ also after an undo. A latest backup that can't be read doesn't count.
- The copy is made with `VACUUM INTO`, under the name `nesso.part`. It must open as a document and be on disk, file and folder, before older backups are deleted. Windows flushes files only; after a power loss, the order of the renames rests on the file system.
- If a backup fails, saving goes on and the caller is told. It is tried again with `retry`, at the next opening, or the next day, not at every change: with a full disk that would slow everything down.
- **Restoring,** for a document that doesn't open, checks a copy of the backup, sets the document aside, and then puts the copy in its place. The files SQLite keeps next to the document move with it: a log left there would be applied to the restored one. If the computer stops halfway, the document is `missing`, and restoring again works. Nothing set aside is ever deleted.
- **Starting from empty** sets aside the document, if there is one, and then the backups, or those of the new document would replace them one by one. The backups go last, so until then they can still be restored.
- `recovery` says whether a document that didn't open can be replaced, which is only if it is `damaged`, `missing`, or of an `older-format`, and finds the latest backup that can be read. Both ways of replacing it check again under the lock, and do nothing if it opens: another window may have replaced it in the meantime.
- **Going back to a backup,** for a document that opens, is one change like any other, `Storage::go_back`: it makes again, updates, and deletes what differs, so undo takes it back, and other computers get it like the rest. A type whose declaration isn't the one of the backup any more keeps the records of now, and so does one whose records need some of those. Only what belonged to something that isn't in the backup goes with it, as in any deletion: refusing instead would rule out nearly every backup made before a plugin changed its data. The caller is told which types stayed. A backup in which something has an id that here belongs to another type, also once deleted, is refused before anything changes. A type that only the backup has is declared again. A note's unchecked originals don't come back apart: their lines are in the text.
- **Before going back** the document is added to the backups, without deleting the oldest, which can be the one to go back to. A day can so have several, and they go only with their day: trying one copy after another doesn't push out the older ones, or the person would lose some before looking at them. The added one is dated after the latest, also if the clock was once ahead, or it would be the first to go.
- **In a folder the person chose,** each document has a folder of its own, such as `nesso-1f0c…`: two computers can use one disk, and deleting the old ones never touches the backups of the other. The settings have its path, not the one of the folder it is in, because it is made only when the person chooses: if it is gone, the disk isn't there, and making it again would write on the disk under it. Going back to the default folder forgets it, so the same disk then gets a new one. So does starting from empty, and the new document gets another in the same folder, or the default one if the disk isn't there. The backups made before a choice stay where they were, and `recovery` looks in both places.
- **A copy saved anywhere** is written next to where it goes and replaces what is there only once whole. It can't go among Nesso's own files.

### Shared folder

`Storage::link` shares the document through a folder that a service such as iCloud Drive or Dropbox keeps equal on several computers, and `Storage::watch` starts the thread that exchanges files there. Nothing is encrypted by us.

```
5c1e0a9b7d24/                a computer
5c1e0a9b7d24/7.full.json     all that it had
5c1e0a9b7d24/8.json          what it wrote after that
5c1e0a9b7d24/~9.tmp          being written
```

- **Each computer writes only its own files,** each once, so the service never has to choose between two versions of one. The names it gives to its own copies aren't exact, and don't count.
- **Nobody waits for the others.** One reads the files of another in order or, if the next isn't there or can't be read, goes on from the latest full one, so months away are no special case. Only a full file has what others wrote.
- **A full file comes** the first time, when asked, and when those after the last weigh more than it and than 64 KB, or are 1,000. The files before it go only when there is one after it, so whoever is reading them has time.
- **Only what is on disk is sent,** after five seconds without changes, or a minute in a long series: after a crash the others would otherwise have what this computer lost. While something can't be saved nothing is sent, and it is tried again. Closing sends the rest, for at most two seconds.
- **What arrives waits for `Storage::receive`,** which takes in up to 500 records at a time, fewer if long notes were written on both sides, because the window waits for them. A file counts as read in the same transaction as the last of them, so if the app stops halfway it is read again. Closing, or leaving the folder, takes in the rest first.
- **A change made halfway takes in the rest first,** or a deletion wouldn't count for what hangs from the record and hasn't arrived yet, and the record would come back. A new declaration does the same, or it would delete what is hidden only because what it needs hasn't arrived yet. Writing in a field, which deletes nothing, doesn't wait.
- **A type of a plugin with another declaration** can't be merged, so its records go in `waiting`: they are counted for the person, passed on in the full files as they arrived, and taken in once the declaration here is the same. A type that isn't known here is declared.
- **The folder shows two copies that write as one computer:** each file has a random mark, and before sending a computer looks for the last it wrote. If it is another, or is gone, this becomes a new computer, gives it what it wrote after the last file that is surely there, and sends a full file. The mark is saved before writing the file, so a crash in between doesn't look like that. Deleting the folder of a computer in use so loses nothing: it sends everything again.
- **The folder is of the document that most computers have there,** or, if equal, of the one with the lowest id: two can both start in a folder that looks empty to them, and this way only one of them has to ask. Linking a folder with another document asks only if both have records, also if they only wait for a plugin. "Use the one in the folder" makes a backup first, and what was here isn't deleted for the others.
- **A folder that isn't there is never made:** its disk isn't connected, and making it would write on the disk under it.
- **After a clock far ahead** the others refuse what was written then. `Storage::write_again`, once the clock is right, gives it dates of now, also to what waits for a plugin: whoever wrote it may not have it any more.
- **What is in a file was written by someone else,** so it is checked like the document's, and refused in full, with the reason, until the file changes. The one exception is a mistake that only the merge finds: the parts before it are valid and stay.
- **Removing a computer** takes in its remaining files, then publishes a durable full file. Already-read files needn't be opened again. It stops for unread iCloud placeholders and checks again for them and for new or changed files before deleting the computer's folder. A computer still writing after that check finds its folder gone and sends everything again.

`8.json` of the example above, spread over more lines than Nesso uses:

```json
{
  "format": 1,
  "document": "79045923-e4b9-49fe-8641-82f7c5bb1230",
  "computer": "5c1e0a9b7d24",
  "name": "Studio",
  "number": 8,
  "mark": "9732f21a-441f-4119-8eb7-cd902ed728b1",
  "full": false,
  "seen": { "5c1e0a9b7d24": 1797931285000 },
  "types": [
    {
      "type": "concept",
      "version": 1,
      "fields": { "name": "text", "note": { "type": "text", "optional": true } },
      "key": [],
      "records": {
        "7b2e4c18-05af-4d3c-9e71-c4a8f6d2b019": {
          "fields": { "name": "Memory" },
          "changed": { "5c1e0a9b7d24": 1797931285000 },
          "note": [{ "5c1e0a9b7d24": [1797931285000, "What stays.", []] }, {}, {}]
        }
      }
    }
  ]
}
```

| Key | Meaning |
|---|---|
| `format` | goes up when an older Nesso couldn't read it, so also when one of Nesso's record types changes |
| `document`, `computer`, `number`, `full` | they must be those of the folder and of the name of the file |
| `name` | of the computer, for people |
| `mark` | random, to know one's own file |
| `seen` | what whoever has read it has seen, together with the files before unless it is full |
| `types` | the records by declaration, each with the columns that aren't empty, [as in the document's file](#files); first the types that others refer to, or taking in a part of a file could make thousands of records appear at once |

With 68,000 records a full file is about 20 MB. Writing or reading it takes the thread about 0.3 seconds; the window waits for at most 10 ms at a time, also when that is all new or after months away. Only a change made halfway in such a file waits for the rest, up to about 0.7 seconds, once. A look at the folder that finds nothing takes less than a millisecond on a local disk.

What it can't do:

- A deletion made here counts as having seen what is only waiting for its plugin.
- What waits for a declaration that nobody uses any more, because its author made the records again under another, goes on waiting, being counted, and being passed on. So do deleted records that arrive under a declaration of before. Having seen it isn't a reason to drop it: whoever passes it on has seen it too, and may have the only copy.
- When [opening gives the document a new computer id](#files), it adds one entry to everybody's list, with a folder and a full file of its own.
- After a crash halfway in a file, something deleted before that file is read again can come back.
- After an older copy was written over the document, what this computer had created and deleted later can come back: only what is newer than its last file or, if another took its place or it is gone, than the one before it. If both had then written a file with the same number, this one finds out only at its next change, and what was in its own arrives with that.
- After leaving a folder that didn't answer and linking it again, a file that was still being written can replace a new one. That too is found at the next change.
- Of the types that wait and whose declaration has come, one that is refused holds up the others. The status says why.
- A computer that isn't used any more, or an id that was left, stays in the list until someone removes it. It can't be removed from the page if its last file is damaged or dated too far ahead, or if nothing of it ever arrived: only by deleting its folder by hand. Whoever hadn't read all of it by then doesn't get the rest until another computer sends everything.
- Removing can't notice a file that the service hasn't shown here in any form.

## Components

`crates/ui` holds everything that gives Nesso its look. It is not a port of `@nesso-how/ui`: Rune Kit already has most components, so the crate gives them our look and adds only what they lack. It knows neither the core nor the host: it receives values and reports events. Each component has a file in `src/components`, which says how it differs from Rune Kit's, and scenes in the gallery.

- **Theme.** `theme(dark)` is a Rune Kit theme with the colors of the theme in use, and the current app's sizes and spacing. Only the values our components read are set; Rune derives the others.
  - **It gets seven colors,** light and dark, through `use_theme`, and doesn't know where they come from. The rest, such as what is under the pointer and the text of the primary button, is worked out from them, by amounts that give Kernel the colors it had when each was written by hand. So a theme can't forget one, and a new component asks nothing of the themes that are there.
  - **The presets** are the same in every theme when light. When dark they are the background plus a fixed amount, as the current Nesso's themes choose them by hand, within 2 of 255 per channel.
  - **Kernel's colors are there too,** the same as in its plugin, for the gallery and for when the chosen theme can't be used. A test compares them.
- **Font.** Geist is the whole font, 169 KB, because the subset in Rune has no `ł`, `ż`, or Cyrillic.
- **Scene,** the plane of the map and the graph, is ours because Rune Kit lacks it. The curves of a layer are a single element, because one each costs much more. Zooming and moving don't draw it again, so they stay smooth however much it holds. `Picture` draws the same layers without a window, whole, at twice their size or less if the image would pass Rune's limits.

**Languages.** The interface is in English and Italian. All its texts, those of the app too but not those of plugins, which bring their own, are in `languages/nesso/en.json` and `it.json`, by key, and `rune-i18n` puts them in the program when it is built. The app speaks the one chosen in the settings, or else the first of the system's that it has, or English. Changing it enables the plugins again, because they read their texts when they start.

- **To add a text,** give it a key in both files and write `t!("the-key")`. `t!("create-name", name = query)` fills `{{name}}`, and `plural!("count.concepts", n)` picks between `count.concepts.one` and `.other`. An unknown key doesn't compile, and a test fails if a language lacks a text or has other placeholders. A placeholder that the code doesn't fill is only seen on screen: it stays empty.
- **A button never ends in "…".** It stays where the sentence is unfinished, as in "Connect to…", where something is going on, and in "Settings…" in the system's menu, which is how the system writes it.
- A text is a whole sentence, never pieces joined in the code, because their order and endings change with the language. `language::list` and `language::date` write lists and dates as the language does.
- The names people give are data and are never translated; "Untitled", for what has none, is a text.
- **To add a language,** list it in `languages/locales.json`, next to its file. On macOS it also needs a folder like `crates/app/it.lproj`, named in the `resources` of the bundle: without it the system shows its own dialogs, such as the one to choose a file, in English. The texts of the bundled plugins are in their code and manifest, where one that is missing shows in English and fails no test.
- Rune's own labels, such as those of the system's menus, come from the same files.

**Gallery.** A window with a scene per component in its states. It is an example, so it is never part of the app. To save a scene as an image, `--settle` is needed: a tree draws its rows only after it knows its height.

```sh
cargo run -p nesso-ui --example gallery -- --scene tree --settle --snap tree.png --theme dark --size 308x560
```

## App

`crates/app` is the program, `nesso`. Without arguments, or with Rune's, such as `--scene`, it opens the window; otherwise it is the CLI, which would be no lighter as a program of its own, since running plugins requires Rune. `NESSO_DATA=/some/folder cargo run -p nesso-app` opens it on another document.

`rune bundle -p nesso-app` makes the Mac app to install, `target/bundle/Nesso Next.app`. The name, the id, and the green icon keep it apart from the current Nesso, so both can be installed. A local Mac build is signed only for the computer that makes it. `.github/workflows/release.yml` builds the Apple silicon app for approval by Apple, Rune's unsigned per-user Setup for Windows, and the archives for Linux. The draft becomes visible only after every platform and its feed are ready. Release builds ignore `--scene`, so agents don't open them.

| Rule | Checked by |
|---|---|
| The app takes controls only from `crates/ui` | the compiler: the app doesn't declare `rune-kit` |
| Colors come only from the theme, and the app doesn't build its own controls | `clippy.toml` in `crates/app` forbids building colors, making a box clickable, and styling its hover and press |

### Updates

`rune-update` looks for a new version, downloads it, checks it, and puts it in place of the app. `updates.rs` only connects it to the window.

- **On macOS, Apple's signature is the proof.** The app must be signed by our team, approved by Apple, with its own id and a newer version matching `latest.json`. Only a copy signed by our team can replace itself.
- **On Windows and Linux, Ed25519 is the proof,** with the same keys. `latest-windows.json` and `latest-linux.json` sign the version, sequence and digest of the archive. The signing step checks that the secret seed matches the primary pin and that there is a distinct spare pin. The spare seed stays offline. The sequence follows the app version and is kept outside the install folder. Only a copy installed by Rune, with its receipt, offers in-app updates. If replacement is blocked, it can offer the official download page. A bad signature is an error.
- **Only the window updates, never a command.** A command must not use the network without being asked, nor find another version under it halfway. "Restart" isn't a command either: it would let an agent close the window while the person writes.
- **"Restart" quits as the person would.** The update starts only once the document is saved and closed (`Phase::Closed`). If saving fails, the app stays open and the update waits. If the update can't start, the document opens again.
- **Close Nesso before running Setup or its uninstaller by hand.** Rune may stop a running copy after waiting for it to close. An update replaces the whole program folder, and uninstall removes it. Any document or backups saved inside that folder go with it.
- **On Linux an update replaces the whole program folder too,** so Rune refuses to install or update when the data folder is inside it. Backups saved there go with it. Installing again by hand doesn't stop an open window, which goes on with the old version until it closes.
- **Windows Setup has no window of its own.** It installs and opens Nesso. If it fails after a double-click in Explorer, it shows no error. The Windows version requirement is on the release page and in the README.
- **The news** are in `crates/app/news`, one file for each language, and a test wants every version in all of them. The app shows them, and a release takes its notes from there. A toast offers them once, when `window.json` has another version: it doesn't open them, because who has just restarted wants to go on with what they were doing.
- **Commands go on while the app is replaced.** They run the same program, which `rune-update` would otherwise stop.
- **An update can come with a document it can't open,** until this app replaces the current Nesso.

### The document in the window

- **Its phases** need no `Attempt`: each happens once at a time, so no answer can be taken for another.
- **Changes** all go through one function, which runs commands as the person and then redraws the window.
- **Errors** a person can meet are said in their language by `explain`, in `messages.rs`, from the code of the error. The others are for who writes plugins or shouldn't happen, and stay in English, as does the reason inside.
- **Closing** first saves the text being written, and stops if it is refused, then waits for the disk, and asks whether to close anyway if something can't be saved. When the system is logging out or shutting down the window blocks until it is saved, because asking to wait would cancel the logout. If a restore or shared-folder operation is in progress, closing waits for it. If it fails or the shared folder needs a choice, the window stays open to say so.
- **While it goes back to a backup** the window has no document, because a background thread has it: with 68,000 records that takes about 2 seconds. So commands are refused as while it closes, and what was waiting, such as the request of an agent, is dropped: it was about what was there before. Plugins start again after it only if one was turned on or off meanwhile: a plugin that its old records had stopped would otherwise declare its types anew, and undo couldn't go back past that. It starts at the next opening.
- **Sync receives one part per frame.** While writing it waits until the field is left or 30 seconds pass without an edit, even if the cursor is still there. It saves the draft before receiving and keeps waiting if the save fails. Once the arrival finishes, it announces the concepts that came back and still exist, or counts the other surviving records if no concepts came back. The message stays until dismissed. A problem must still be there at a later check before the window announces it.
- **Shared-folder actions** hand the document to a background thread as restoring does: even listing the folder can wait for a download. These are storage settings in the window, like the backup folder, and are not document commands.
- **When the document doesn't open**, restoring a backup is never automatic, because it loses what changed after it.
- **The settings** are in `settings.json`, apart from `window.json` because losing the width of a panel doesn't matter, while losing a choice does. Nesso reads them before opening the document, even a damaged one, and applies a choice only once it is saved. If the file can't be read, Nesso says so and never overwrites it; it can be corrected by hand. Plugin and backup choices are read separately, so a mistake in another choice turns no plugin on and stops no backup. Until the mistake is corrected, Nesso doesn't look for updates.
- **The theme** is read before the window exists, so it never opens in one and changes to another. If it isn't there, the window opens in Kernel and says why. Themes are plugins, but run no code and need no document, so the host refuses to enable one. A scene reads no settings: `NESSO_THEME=mist` gives it a theme.
- **Undo has two levels.** In a field it is the field's own. Outside, all that was written in one visit is one step; looking at another window doesn't end the visit. `finish_edit` saves what is left in a field before a change of selection, another command, or closing, so undo goes back in the order things were done. If saving is refused, the text stays in its field.
- **The note strip compares with this computer's latest original.** Lines still in the note that only other computers wrote stay marked; on a computer that wrote none of the originals, their nonblank lines still in the note are marked, with no word comparison. Word differences use Rune's pairing so a long paragraph can show separate edits. Checking the note is its own undo step after any typing; if sync brings in new originals before the command runs, they must be seen before they can be checked.
- **`window.json`** keeps how the window was left, and is written on closing while the document is still locked, so two windows never write it at once. What can't be read there keeps its default, without an error: nothing in it is worth one. On Wayland, Rune reports neither position nor size.
- **A plugin's command from the "…" menu** of the header goes through the phases in `commands.rs`: what it asks, the file it takes, the file it gives. Only one goes on at a time. Files are read and written off the UI thread, and a file is replaced only once the new one is whole.

### Project, selection, and clipboard

- **The open project and the selection are app state,** and there is one selection for the whole window, so plugins work together without knowing each other. Selecting several is done by the app and not by the plugin, so every view that draws a scene has it. Whether a project is pinned is document data, so it syncs.
- **The Delete key** takes a concept out of the open project, and deletes it if it is in no other, or concepts created by mistake would pile up in the graph. For the same reason, deleting a project also deletes the concepts found only there, unless the person keeps them. What would delete a concept from other projects asks first.
- **A relation type no relation uses** is hidden from the list, not deleted: with sync, another device could be creating a relation with it, which would then be lost.
- **Ready-made relation types,** in `relation_types.rs`, come in the list after those in use, in the language of the window, and enter the document as any name that is typed. Enter never completes one: who types "is" wants that name, not "is part of". One in use hides its names in the other languages. They are part of the app and not plugins, as in the current Nesso, because one vocabulary has been enough. The import knows them from the same list.
- **Pasting in another project** brings the same concepts, because concepts are shared; pasting where they were copied creates new ones. No command copies a concept: `concept.create` and `relation.create` are enough.
- **Cutting only marks** the concepts, and the paste moves them in one undo step, so nothing is lost if it never comes.
- **The system's clipboard gets only the names,** for other programs. Which concepts they are stays in the app's memory, and they are pasted only if the clipboard still has those names, because otherwise something else was copied since. It is read off the UI thread, with an `Attempt`.

### Center

- **Plugins.** If one can't be enabled when a document opens, the others still are. One camera serves the window, because only one scene is shown at a time.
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

- Its records always have the same ids, so two images of a scene differ only if something changed, except in `damaged` and those of the backups, which show the time.
- Where something moves for a while, as in the graph, `--at 12` is needed instead of `--settle`.
- A `--script` holds a key such as Shift with `{"t":0.4,"modifier":"ShiftLeft","down":true,"mods":"shift"}`.
- Scenes and tests are in English whatever the system speaks; `NESSO_LANGUAGE=it` chooses the language.

**Measuring.** For agents, only when a change touches drawing or something else it times, such as opening, notes, and the search. It isn't a check, because times change from one computer to another, but a test that runs only when asked, on a made-up document of 2,000 concepts:

```sh
cargo test --release -p nesso-app measure -- --ignored --nocapture
```
