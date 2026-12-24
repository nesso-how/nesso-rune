# Nesso on Rune

This repo is a redesign of [Nesso](https://github.com/nesso-how/nesso), the desktop app for learning with a personal knowledge graph, rewritten in Rust on [Rune](https://github.com/anomalyco/rune).

The basic app works, and we are now opening it to agents. There is no release to download yet: to use Nesso, get the [current app](https://github.com/nesso-how/nesso).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/app-dark.webp">
  <img src=".github/app-light.webp" alt="A project about learning: a note written in Markdown, a new relation on the map, a review, and the graph of every concept.">
</picture>

## What changes

Nesso today is built around concepts and maps. The redesign covers the whole path of learning: **source → excerpt → note → map → review**.

- **Projects become the container.** A project holds what you are studying. Its map is one way to look at it, next to reading and review.
- **A small core, and plugins for the rest.** Maps, reading, and review are plugins that use the same API as anyone else's.
- **Agents work like people do.** They read, edit, and write plugins through a command line and MCP, within permissions you give and can revoke. Every change can be undone.
- **Local first.** Everything works offline. Sync comes later: first through a folder you already share between computers, such as one in iCloud Drive, then through a server that can't read your data.

## What works today

- Projects in groups, with concepts, relations, and notes in Markdown.
- Maps, to connect concepts by hand and give them colors.
- Review, which asks you about each concept when you are about to forget it.
- A graph of every concept, across projects.
- Search by name, undo, and daily backups.
- Agents and scripts in the terminal, which read or edit only if you let them.
- Importing a backup of the current Nesso, which stays as it is.

## Roadmap

[![Roadmap: basic app (done), review (done), agents (now), reading, folder sync, release, server](.github/roadmap.svg)](PLAN.md#2-milestones)

1. **Basic app:** projects, concepts, notes, maps, and the graph.
2. **Review:** questions about each concept, when you are about to forget it.
3. **Agents:** a command line and MCP with permissions, export and import, settings, themes, and commands for writing plugins.
4. **Reading:** PDFs and other sources, with excerpts to keep.
5. **Folder sync:** the same document on all your computers, through a folder they already share.
6. **Release:** plugins made by others, Windows and Linux, and updates. From here on it can replace the current Nesso.
7. **Server:** sync through a server that can't read your data.

## Try it

From the code, with its document in a folder of your choice:

```sh
NESSO_DATA=/some/folder cargo run -p nesso-app
```

On a Mac, `rune bundle -p nesso-app` makes an app to install, `Nesso Next`, which can stay next to the current Nesso. It needs the `rune` command of Rune.

The stored format can still change without a migration, so don't keep anything there that you can't lose.

## Why a rewrite

These changes reach the data model, the plugin API, and the interface at once, so little of the current code would stay as it is.

The current app is a web interface inside Electron. Rune draws a native interface from Rust, which gives us:

- one language for data, storage, and interface, without a browser inside the app;
- plugins in JavaScript that run in a sandbox and draw native views;
- interface checks that run without opening a window, useful to both people and agents.

A [first trial](https://github.com/nesso-how/nesso-rune/tree/c2d0ad4497/spike), no longer in the repo, showed that the riskiest ideas work. In it, preparing a frame of a graph with 5,000 concepts, labels hidden, took about 6.5 ms of CPU time on an M4 Pro, within the 16.7 ms of a 60 fps screen.

We haven't compared its speed with the current app.

Rune is young and its API still changes.

## In this repo

- [`PLAN.md`](PLAN.md): the design still to build, with what is decided and what is open.
- [`ARCHITECTURE.md`](ARCHITECTURE.md): how the new app is made so far, and why.
- [`docs/plugins.md`](docs/plugins.md): how to write a plugin.
- [`AGENTS.md`](AGENTS.md): the rules for working here.

Run every check with `scripts/check.sh`, as CI does. It needs `cargo-deny` (`brew install cargo-deny`).
