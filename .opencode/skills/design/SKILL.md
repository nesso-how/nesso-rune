---
name: design
description: Design a screen or flow with the user through a clickable HTML mockup before any code. Use when the user asks for a mockup, or to design a new screen or flow whose look or behavior PLAN.md leaves open. For one new control, use `--snap` mockups instead, as the `issue` skill says.
---

The mockup settles how something looks and behaves. It is thrown away afterwards, so keep it outside the repo, in the session's temporary folder, and never reuse its code in the app.

1. Read what `PLAN.md` already settles and how the current Nesso (`../nesso`, read-only) does it.
2. Build one HTML page with Nesso's own colors, font, icons, and spacing, and realistic content. Put each screen behind a numbered button, with a light and dark switch. Make what is being decided really work; the rest can be only drawn. Serve it on `127.0.0.1` and open it in the in-app browser, where the user can comment on elements.
3. Before showing it, try it yourself: click through it, look at it in both themes and with the right panel at its narrowest, and check the console.
4. Show one screen at a time. Say in a few lines what it does, what is only drawn, and which choices are open, each with your recommendation.
5. Apply the user's comments and check again, until they approve.
6. Record the approved decisions in `PLAN.md`, not the mockup's details, such as sizes and colors that belong to the theme. Then run `scripts/check.sh`.
