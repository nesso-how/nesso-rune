---
name: issue
description: Draft a GitHub issue from the discussion, or implement an existing one. Use when the user asks to write, create, or implement an issue.
---

If the user names no existing issue, draft an issue from this session's discussion with the matching template in `.github/ISSUE_TEMPLATE/`, asking questions first if there was none, and create it with `gh issue create` once approved.

Otherwise, implement the issue:

1. Weigh its scope against its benefit and propose a simpler alternative when one exists. Then settle its open decisions with the user and record them in the issue, or in `PLAN.md` when they change the design.
2. When a new control needs a placement the issue leaves open, show two or three `--snap` mockups and let the user choose.
3. Build, trim, look, and review as the Workflow in `AGENTS.md` says. When trimming, also merge code, reuse what Rune and the repo already have, and keep only tests that add coverage.

Report `git diff --stat origin/main` with new files included, what you trimmed, and what you could not verify.
