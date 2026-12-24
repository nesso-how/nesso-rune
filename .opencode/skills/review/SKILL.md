---
name: review
description: Run an independent review of the current changes and handle its findings. Use when the user asks for a review, or when the workflow in AGENTS.md requires one before a PR.
---

Launch the `review` subagent on the current changes. If the user names a model, resolve it to an exact ID with the `models` tool, ask if the match is ambiguous, and pass it as the subagent model; otherwise omit the model. If the agent's own model is out of quota or unavailable, ask the user which one to use instead, and name it in the report. In the prompt, name the issue or PR, and list as facts the decisions, exclusions, and checks already run that neither the issue nor `PLAN.md` records. Share no reasoning or suspected problems, so the review stays independent. Do not edit files until it returns.

Verify each finding against the code. Apply without asking only a verified finding with one clear fix that changes no persisted format, plugin API, permission, dependency, or user-visible behavior. List the others by number, each with a recommendation (fix, skip, or discuss), the size of the fix, and the harm of leaving it, and wait for the user's decision.

Send applied fixes back to the same reviewer until it reports nothing new or only findings that await the user. Say which fixes you applied without asking.
