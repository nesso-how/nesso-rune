---
name: release
description: Publish a version of the app for macOS. Use only when the user explicitly asks for a release.
---

Merging a new version in `crates/app/Cargo.toml` publishes it, so nothing else changes that number.

1. Agree on the version with the user, and check that CI passed on the last commit of `main`.
2. Read what was merged since the last release, and write the news at the top of every file in `crates/app/news`: a few lines, only what changes for who uses the app, in their words. Have the user read them.
3. Change the version, run `cargo check -p nesso-app` to update `Cargo.lock`, and open a PR with only this and the news, titled `chore: release X.Y.Z` (`pr` skill). Merge it once the user approves.
4. Watch the `Release` workflow. If GitHub finds no Mac, run it again. If something else fails, fix it on `main`, then start it by hand: `gh workflow run release.yml`. Once a release is published, never change it: make another version.
5. Give the user the link.

To try the build without publishing, start the workflow from another branch: `gh workflow run release.yml --ref BRANCH`.
