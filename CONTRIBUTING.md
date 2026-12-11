# Contributing to Twiins

Twiins supports Claude only for now. How it opens Claude lives in `recipes/claude.toml`.

## Code

- `cargo test --workspace` must pass.
- Core logic lives in `crates/core` and talks to the Mac only through the `System` trait, so every behaviour can be tested without launching anything. Write the test first.
- Every sentence a user can see lives in `locales/en.json`, `es.json` and `pt.json`. A test fails if the three files differ in keys or placeholders.
- Errors shown to users are `UserError` codes with a message that says what happened and what to do next.
- Twiins never modifies an installed app. It makes a local copy per extra profile under `apps/` and remakes it after updates; it never deletes a folder it did not create, and never logs the content of a link.
- Comments only for constraints the code cannot show.

## Reporting a problem

In the app, the error banner has a "Copy details" button. Paste that into your report. It contains versions and counts, never names, folders or links.
