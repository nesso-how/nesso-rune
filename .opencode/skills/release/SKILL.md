---
name: release
description: Publish a version of the app for macOS, Windows, and Linux. Use only when the user explicitly asks for a release.
---

Merging a new version in `crates/app/Cargo.toml` publishes it, so nothing else changes that number. All platforms come out together, or none.

Updates on Windows and Linux are signed with our keys: until `PRIMARY` and `SPARE` in `crates/app/src/updates/signed.rs` are filled in, the workflow stops, even for a trial. Only the user makes the keys, and their secret halves never go through the chat.

1. Agree on the version with the user, and check that CI passed on the last commit of `main`. The one on pull requests runs only on Linux and installs nothing, so also run `gh workflow run nightly.yml` unless it passed on that commit.
2. Read what was merged since the last release, and write the news at the top of every file in `crates/app/news`: a few lines, only what changes for who uses the app, in their words. Have the user read them.
3. Change the version, run `cargo check -p nesso-app` to update `Cargo.lock`, and open a PR with only this and the news, titled `chore: release X.Y.Z` (`pr` skill). Merge it once the user approves.
4. Watch the `Release` workflow. If GitHub finds no Mac, run it again. If something else fails, fix it on `main`, then start it by hand: `gh workflow run release.yml`. Once a release is published, never change it: make another version.
5. Give the user the link.

To try the build without publishing, start the workflow from another branch: `gh workflow run release.yml --ref BRANCH`.
