# AGENTS.md

Twiins runs Claude desktop several times on one Mac, each copy with its own account. Rust core and CLI, a Tauri menu bar app, a small Swift link helper and an Astro landing page.

## Layout

| Path | What it is |
|---|---|
| `crates/core` | All behaviour. Talks to macOS only through the `System` trait. |
| `crates/cli` | The `twiins` command. |
| `app` | Tauri menu bar app. UI in `app/ui`, plain HTML, CSS and ES modules, commands in `app/src`. |
| `helper` | Swift app that receives `claude://` sign-in links and routes them. |
| `recipes/claude.toml` | How Twiins finds and opens Claude. |
| `locales` | Every user-facing string, in `en`, `es` and `pt`. |
| `site` | Landing page (Astro), deployed to Cloudflare. |

## Commands

```bash
cargo test --workspace        # must pass before every commit
./scripts/build-app.sh        # builds dist/Twiins.app
./scripts/build-dmg.sh        # builds dist/Twiins.dmg
cd site && npm ci && npm run dev
```

## Rules

- Never delete or move a user's data. Twiins creates folders, it never removes one it did not make, and it moves to the Trash only after the user confirms.
- Never write into Claude's own session records or into `~/.claude`. One exception: copying an account's sessions into its own folders (`transfer.rs`). Only when the account's window is signed in to the same Claude account and both windows are closed, after a backup, without overwriting anything, and only reading from the original Claude.
- Never modify the installed Claude app. Extra accounts run from copies under `~/Library/Application Support/Twiins/apps`.
- Tests use temporary folders, never the real home folder.
- Never log the content of a sign-in link.
- Write the failing test first, in `crates/core`, against a fake `System`.
- Any text a user can read goes into all three locale files; a test checks they match.
- Errors shown to users are `UserError` codes that say what happened and what to do.
- Comments only for constraints the code cannot show.

## Commits

Short English titles in the imperative (`Add DMG build to CI`). A body only when the reason is not obvious. Work goes through pull requests, squashed into `main`.
