---
name: pr
description: Commit, push, and open a pull request, then watch it. Use only when the user explicitly asks to open a PR.
---

Run `scripts/check.sh`, unless it already passed on these exact files, and commit the changes on a branch other than `main`. Push it and open a PR with `.github/pull_request_template.md`, one logical change per PR. The title becomes the squash commit, so write it as a Conventional Commit. For UI changes, name the scenes you inspected.

Enable auto-merge only if the user asks for it. Watch the PR until it is merged or blocked. If it falls behind `main` without conflicts, update it with `gh pr update-branch`; report conflicts and failed checks as blockers.
