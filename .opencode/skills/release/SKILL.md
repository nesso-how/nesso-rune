---
name: release
description: Publish a version of the app for macOS. Use only when the user explicitly asks for a release.
---

1. Agree on the version with the user. If it isn't already the one in `crates/app/Cargo.toml`, change it there, run `cargo check -p nesso-app` to update `Cargo.lock`, and merge that alone as `chore: release X.Y.Z` (`pr` skill).
2. Check that CI passed on the last commit of `main`, then tag that commit `vX.Y.Z` and push the tag. This publishes the release, so confirm with the user first.
3. Watch the `Release` workflow. If it fails before the release exists, fix it on `main`, then move the tag. Never move the tag of a published release: make another version.
4. Read the notes that GitHub wrote, which are the titles of the pull requests, and give the user the link.

To try the build without publishing, start the workflow by hand: `gh workflow run release.yml`.
