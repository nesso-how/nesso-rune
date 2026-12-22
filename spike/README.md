# Spike: Nesso graph on Rune

Temporary code, to be deleted once the new app replaces it. Run the commands below from this folder.

A macOS spike for viewing Nesso v4 JSON-LD as a directed graph. It uses Rune for
the canvas, native file picker, and camera, and ports the Nesso overview's
d3-force layout. Parsing and layout times go to stderr.

```sh
cargo run
cargo run -- --scene fixture --snap ../target/fixture.png
cargo run -- --scene fixture --tree ../target/fixture-tree.json
```

Run `rune dev` from this folder for hot reload (requires Dioxus CLI `0.7.10`).
Function-body edits in `src/main.rs` and `src/graph.rs` can patch live; structural edits rebuild and restart the app.

Click **Open…** to load a `.jsonld` or `.json` file. Drag or two-finger scroll to
pan, and pinch or use the mouse wheel to zoom. Hover a bubble to highlight its
neighbors and show relation labels.

The renderer button cycles through the built-in Rust renderer and the plugins in
`plugins/`. Each runs in its own sandboxed PsychoScript VM and draws through `ui.scene`, a host node
(`src/plugin.rs`) that knows shapes and text, not concepts. The host supplies the
document with its maps, the camera, and two services: `require("@nesso/force")`, the
Rust force simulation, and `require("@nesso/document")`, whose `apply(operation)`
edits the Rust model; the host then reloads every plugin with the new document.
Geometry travels as packed `f32` bytes, and drags on the scene's hit shapes reach the
plugin as `onDrag` events with the shape's index and world position. A plugin's
`toolbar(view)` export (`null` for none) draws its own controls beside the app's, and
changing the scene's `fit` value fits the camera again. Saving a script reloads it in
place.

- **Overview JS** (`plugins/overview/init.js`) redraws the whole graph. Dragging a
  concept pins it in the simulation, which ticks each frame; Esc puts every concept
  back. After a reload the layout restarts from rest.
- **Concept map JS** (`plugins/conceptmap/init.js`) draws one of the document's maps
  at its saved positions, colors, bold and italic, with Nesso's relation curves,
  bends and bundles. Its toolbar picks the map. Dragging a concept moves it; on
  release the plugin applies a `concept.position` operation, so the move outlives a
  map switch. Esc cancels a drag. Scripts can't measure text, so node widths come
  from the character count, as in Nesso.

Click a concept in any renderer to edit its note; plugins ask for it with
`select(id)` from `@nesso/document`. `src/note.rs` edits the Markdown source itself in
Rune Kit's `TextArea` and only hides or styles its syntax on screen, away from the
caret, so untouched text can't change. ⌘B and ⌘I toggle bold and italic. Edits stay in
memory: the spike never writes the file.

```sh
cargo run -- --scene plugin-fixture --snap ../target/plugin-fixture.png
cargo run -- --scene conceptmap-fixture --snap ../target/conceptmap-fixture.png
```

```sh
python3 fixtures/generate.py             # defaults to 1000 and 5000
python3 fixtures/generate.py 2000        # any other size; load through Open…
cargo run --release --features rune/tooling -- --scene synthetic-1000 --snap ../target/synthetic-1000.png
cargo run --release --features rune/tooling -- --scene synthetic-5000 --snap ../target/synthetic-5000.png
```

The pinned Rune revision needs a Cargo version that accepts its workspace
feature overrides; `../rust-toolchain.toml` selects the verified toolchain.
