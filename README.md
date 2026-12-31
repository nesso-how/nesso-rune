# Nesso on Rune

This repo is a redesign of [Nesso](https://github.com/nesso-how/nesso), the desktop app for learning with a personal knowledge graph, rewritten in Rust on [Rune](https://github.com/anomalyco/rune).

The basic app works, also with agents. You can try it on a Mac with Apple silicon from the [releases](https://github.com/nesso-how/nesso-rune/releases), but not for real work yet: a new version may not open the document of the one before. For that, get the [current app](https://github.com/nesso-how/nesso).

Windows releases with Setup require Windows 11 x64, version 24H2 or later. Setup is unsigned: Windows shows a warning, and Smart App Control can block it.

Linux is coming with one of the next releases: x64, with glibc 2.35 or later, as in Ubuntu 22.04 or Debian 12.

<!-- Made by scripts/animation.py: run it again when the interface shown here changes. -->
<img src="https://raw.githubusercontent.com/nesso-how/nesso-rune/media/app.webp" width="840" alt="A project about learning: an agent asks for permission and adds concepts to the map, then come a note written in Markdown, a new relation, a review, and the graph of every concept.">

## What changes

Nesso today is built around concepts and maps. The redesign covers the whole path of learning: **source → excerpt → note → map → review**.

- **Projects become the container.** A project holds what you are studying. Its map is one way to look at it, next to reading and review.
- **A small core, and plugins for the rest.** Maps, reading, and review are plugins that use the same API as anyone else's.
- **Agents work like people do.** They read, edit, and write plugins through a command line, within permissions you give and can revoke. Every change can be undone.
- **Local first.** Everything works offline. Your computers sync through a folder they already share, such as one in iCloud Drive, and later also through a server that can't read your data.

## Roadmap

[![Roadmap: basic app (done), review (done), agents (done), folder sync (done), release (now), reading, server, mobile](.github/roadmap.svg)](PLAN.md#2-milestones)

1. **Basic app** (done): projects in groups, concepts with notes in Markdown, maps, a graph across projects, search, undo, and daily backups. It can import a backup of the current Nesso, which stays as it is.
2. **Review** (done): questions about each concept, when you are about to forget it.
3. **Agents** (done): agents and scripts work from the terminal, and read or edit only if you let them. They can also write plugins, try them on made-up documents, and load them in the open window for you to try: start from `nesso help plugin`.
4. **Folder sync** (done): the same document on all your computers, through a folder they already share, such as one in iCloud Drive or Dropbox.
5. **Release** (now): plugins made by others, and Windows and Linux. From here on it can replace the current Nesso.
6. **Reading:** PDFs and other sources, with excerpts to keep.
7. **Server:** sync through a server that can't read your data.
8. **Mobile:** a small app for iPhone and Android, to review, read, and add concepts on the go.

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
- plugins that are easier to write, in a lighter sandbox. Today the panel of a plugin is a web page in an isolated frame, with its own styles and a build. Here a plugin is a script in [PsychoScript](https://github.com/anomalyco/psychoscript), a JavaScript that reaches no files, network, or processes, with limits on time and memory. It declares its views in TSX, with no build and no CSS, and Nesso draws them with the same controls as the rest of the app;
- a better way in for agents. Today they have a fixed set of MCP tools. Here they also write scripts, with the same API and sandbox as plugins, and run them from a command line. A script reads only what it needs, makes all its changes in one undo step, and can become a plugin;
- interface checks that run without opening a window, useful to both people and agents.

A [first trial](https://github.com/nesso-how/nesso-rune/tree/c2d0ad4497/spike), no longer in the repo, showed that the riskiest ideas work. In it, preparing a frame of a graph with 5,000 concepts, labels hidden, took about 6.5 ms of CPU time on an M4 Pro, within the 16.7 ms of a 60 fps screen.

Version 0.1.3 compared with the current app, 1.0.0-beta.51, on an M4 Pro with an empty document:

| | Current Nesso | Nesso on Rune |
| --- | --- | --- |
| Time to open the window | 0.38 s | 0.17 s |
| Memory once open | about 290 MB | about 60 MB |
| Size once installed, for Apple silicon | 381 MB | 79 MB |
| Code of the app | 41,000 lines | 25,000 lines |
| Code of the review plugin | 1,700 lines | 370 lines |

Lines leave out tests, the scenes used to check the interface, and blank ones. The new app does less so far, so its numbers will grow. The time is the median of five openings after the first, and the memory adds up all the processes of the app. We haven't compared them with a large document.

Rune is young and its API still changes.

## In this repo

- [`PLAN.md`](PLAN.md): the design still to build, with what is decided and what is open.
- [`ARCHITECTURE.md`](ARCHITECTURE.md): how the new app is made so far, and why.
- [`docs/plugins.md`](docs/plugins.md): how to write a plugin.
- [`AGENTS.md`](AGENTS.md): the rules for working here.

Run every check with `scripts/check.sh`, as CI does. It needs `cargo-deny` (`brew install cargo-deny`).
