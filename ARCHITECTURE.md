# Architecture

What exists today, and why when the choice isn't obvious. What is still to build is in [PLAN.md](PLAN.md).

The repo has one crate of the new app, the core, and `spike/`, the first trial of Rune, deleted once the new app replaces it.

## Core

`crates/core` answers one question: what is valid? It receives operations and answers with the new data or an error. Something belongs here only if plugins that don't know each other must agree on what it means, or if a plugin's mistake could damage other plugins' data or security. In short: if it must hold without a screen and without a disk, it is core.

It never uses Rune, files, the network, the clock, or randomness: callers pass in times and ids. Two checks hold this:

- The crate is `no_std`, so the compiler refuses all of `std` that touches the outside. A list of forbidden functions in `clippy.toml` would always miss some. It also rules out `HashMap`, whose order is random: the core uses `BTreeMap`, which takes about 33 ms instead of 19 to open 30,000 records.
- `crates/core/deny.toml` allows no dependency at all, Rune included. `proptest` is used by tests only.

### Data

| Record type | Fields | Why in the core |
|---|---|---|
| `concept` | `name`, optional `note` in Markdown | The common language of plugins |
| `relation` | `source` and `target`, both concepts; optional `type` | Same |
| `relation-type` | `name` | Same |
| `project` | `name`, optional `note`, `group`, `pinned` | Map, review, and reading must know what you are working on |
| `membership` | `project`, `concept`: its key | Says which concepts are in a project |
| `group` | `name` | Organizes projects in the Explorer |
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

Data changes only through batches of `create`, `update`, and `delete`:

- A batch passes in full or not at all, and is undone together. References and the rules about relations are checked once it is complete, so its operations can create a record before the one it points to.
- Only the given fields change, so changes to different fields merge.
- Deleting a record that the same batch already took away is not an error: a concept and its relations can be deleted together, in any order.
- Each batch has an author, person, plugin, or agent, and the name of its command. Both stay on its undo step.
- A batch that changes nothing leaves no undo step, and a new one drops redo.
- A count per record type grows with every change, so a view knows when to redraw.

**Permissions** are the record types a caller can read and write, not single changes: whoever can rename a concept can also delete it. A batch is checked against the permissions passed with it, for the records its operations name. What a deletion takes with it through references is always allowed, whatever its type. The same check is available on its own, for reading and for commands.

**Errors** have a stable code, in `ErrorCode`, and a message that says how to fix the problem: agents read them too. Invalid input never panics.

### Tests

`document/tests.rs` covers each rule. `document/properties.rs` applies random sequences, valid and not, and checks that the document stays valid, that undo and redo restore it exactly, that a rejected batch changes nothing, and that a deletion leaves what a simpler, slower version of the rule would.
