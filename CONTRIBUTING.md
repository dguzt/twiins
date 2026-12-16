# Contributing to Twiins

Twiins supports Claude only for now. How it opens Claude lives in `recipes/claude.toml`.

## Build it

```bash
./scripts/build-app.sh      # dist/Twiins.app
./scripts/build-dmg.sh      # dist/Twiins.dmg
cargo test --workspace
```

```bash
open dist/Twiins.app
```

Local builds are signed ad hoc, with the same hardened runtime as a release. To sign with your own Developer ID, set `TWIINS_SIGNING_IDENTITY` to the name of the certificate.

## Release

Merging to `main` publishes nothing. To release, open Actions › Release › Run workflow on GitHub and choose:

- `patch` for fixes: 0.2.0 becomes 0.2.1.
- `minor` for new features: 0.2.0 becomes 0.3.0.
- `major` for a very large change: 0.2.0 becomes 1.0.0.

It raises the version, tests, builds, signs, notarizes and checks the app. Only then does it save the version and its tag on `main`, publish the release and deploy the site. It stops if a secret is missing, Apple does not accept the app or `main` changed meanwhile; delete the draft release, if there is one, and run it again.

To correct the site without a release, run Actions › Site › Run workflow.

| Secret | Contents |
|---|---|
| `APPLE_CERTIFICATE_P12` | The Developer ID Application certificate and its key, as a base64 `.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | The password of that `.p12` |
| `APPLE_API_KEY_P8` | An App Store Connect team key with the Developer role |
| `APPLE_API_KEY_ID`, `APPLE_API_ISSUER_ID` | The identifiers of that key |
| `TAURI_SIGNING_PRIVATE_KEY` | The key that signs in-app updates |

`./scripts/verify-release.sh <folder>` checks a downloaded `Twiins.dmg` and `Twiins.app.tar.gz`.

The website lives in `site/` (Astro): `cd site && npm ci && npm run dev`.

## Layout

| Path | Contents |
|---|---|
| `crates/core` | Accounts, launching, finding running copies, link routing decisions |
| `crates/cli` | The `twiins` command-line tool |
| `app` | The menu bar app (Tauri) and its accounts window |
| `helper` | The Swift app that receives sign-in links and delivers each to one window |
| `recipes` | How Twiins opens Claude: its folders, launch flags and session files |
| `locales` | One file per language: English, Spanish and Portuguese |
| `site` | The website, deployed to Cloudflare |

## What an account is

A name, a colour, a data folder and a config folder. Accounts are listed in `~/Library/Application Support/Twiins/profiles.json`.

A new account called Acme gets two folders of its own, beside Claude's usual ones:

| Folder | What lives there |
|---|---|
| `~/Library/Application Support/Claude-acme` | Sign-in and the Code tab's list of sessions |
| `~/.claude-acme` | Claude Code: sessions, history, skills, plugins and settings |

- `~/.claude-acme/CLAUDE.md` tells Claude where this account's sessions are. Twiins writes it once and never replaces one that exists. If a folder with that name exists, the account becomes `acme-2`.
- `~/.local/bin/claude-acme` opens Claude Code on `~/.claude-acme`. Plain `claude` stays as it was. Twiins never overwrites a file it did not write there.
- An account made from the original Claude, or from folders you already have, uses them as they are: never moved, deleted or written into.
- A copy starts with `Contents/MacOS/twiins-launch`, a script that opens Claude's own executable with the account's `--user-data-dir` and `CLAUDE_CONFIG_DIR`, so it opens on the right account from the Dock or Finder too.
- The installed Claude always uses `Claude` and `~/.claude`. An account cannot pair Claude's usual data folder with other settings; ones made by older versions keep working from Twiins, with a warning.
- Removing an account only takes it off the list. Sessions and space can restore it or move its folders to the Trash after a warning. Twiins never deletes a folder outright.
- Twiins' own folder, `~/Library/Application Support/Twiins`, keeps the app copies, the certificate that signs them, the list of accounts and the backups made before copying sessions.

## Sign-in links

With several Claude windows open, macOS gives a sign-in link to one of them, often the wrong one. With "Send sign-in links to the right account" on, the helper receives `claude://` links. It comes on with the second account, unless the person switched it off. Claude takes the links back every time it starts, so Twiins checks every few seconds and recovers them while it is running. With one account open the link goes straight to it; with several, Twiins asks which. Turning it off gives the links back to Claude.

## Command line

`target/release/twiins` does everything the app does:

| Command | What it does |
|---|---|
| `twiins list` | Accounts and whether each is running |
| `twiins adopt Work` | Keep the original Claude as an account, in place |
| `twiins add Personal --colour orange` | Create an account with its own folders |
| `twiins open personal` | Open, or bring to the front |
| `twiins edit personal --name Home --colour green` | Rename an account or change its colour |
| `twiins health` | Check that every account can open |
| `twiins remove personal` | Remove from the list; its folders and sessions stay |
| `twiins space` | Removed accounts whose folders are still on your Mac |
| `twiins restore personal` | Put a removed account back |
| `twiins free personal` | Move a removed account's folders to the Trash, after asking |
| `twiins links claim` / `release` / `status` | Turn link routing on or off, or check it |

## Rules for code

- `cargo test --workspace` must pass.
- Core logic lives in `crates/core` and talks to the Mac only through the `System` trait, so every behaviour can be tested without launching anything. Write the test first.
- Every sentence a user can see lives in `locales/en.json`, `es.json` and `pt.json`. A test fails if the three files differ in keys or placeholders.
- Errors shown to users are `UserError` codes with a message that says what happened and what to do next.
- Twiins never modifies an installed app, never deletes a folder it did not create, and never logs the content of a link.
- The interface follows Nielsen's usability heuristics, and text colours are contrast-checked in light and dark.
- Comments only for constraints the code cannot show.

## Known technical limits

- Copies are signed on your Mac only. After Claude updates, Twiins remakes each copy in the background once it is closed, which takes a few seconds.
- A copy cannot use passkeys, security keys or Microsoft sign-in, which need Anthropic's signature.
- A copy opened from the Dock or Finder runs the Claude version it was made from until it closes and Twiins, if it is running, remakes it.

## Reporting a problem

In the app, the error notice has a "Copy details" button. Paste that into your report. It contains versions and counts, never names, folders or links.
