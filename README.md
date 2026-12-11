# Twiins

Run Claude desktop twice, each window with its own account, skills and plugins. Twiins never changes your installed Claude. The account on Claude's usual folder opens it as is; every other account opens from its own local copy, with its name and a coloured letter on the icon, so the Dock and Cmd-Tab tell them apart. Each profile gets a separate data folder, and sign-in links go to the right window.

Status: early version for macOS, for Claude only. Windows is planned.

Website: https://dguzt.github.io/twiins/

## Install

Download `Twiins.dmg` from the [latest release](https://github.com/dguzt/twiins/releases/latest), open it and drag Twiins to Applications. It runs on Apple silicon Macs with macOS 12 or later.

This early version is not notarized by Apple, so the first time macOS says it cannot check it. Open System Settings › Privacy & Security and click "Open Anyway" next to Twiins.

## Build it

Build and start the menu bar app:

```bash
./scripts/build-app.sh
```

```bash
open dist/Twiins.app
```

The Twiins icon in the menu bar (two small i shapes) lists your profiles. Click one to open it, or to bring it to the front if it is already open. "Profiles…" opens a window to create and remove profiles.

### Sign-in links

When you sign in to Claude in the browser, the browser hands a link back to Claude. With several Claude windows open, macOS gives that link to one of them, often the wrong one.

Turn on "Send sign-in links to the right profile" in the menu and Twiins receives those links instead. With one profile open the link goes straight to it. With several open, Twiins asks which profile it is for. Turn the option off to put things back exactly as they were.

### From the terminal

The same operations are available as a command-line tool at `target/release/twiins`:

| Command | What it does |
|---|---|
| `twiins list` | Profiles and whether each is running |
| `twiins adopt Work` | Keep the current install as a profile, in place |
| `twiins add Personal --colour orange` | Create a profile with its own folders |
| `twiins open personal` | Open, or bring to the front |
| `twiins edit personal --name Home --colour green` | Rename a profile or change its colour |
| `twiins health` | Check that every profile can open |
| `twiins remove personal` | Remove from the list; its folders and sessions stay |
| `twiins space` | Removed profiles whose folders are still on your Mac, with size and sessions |
| `twiins restore personal` | Put a removed profile back, with its folders and sessions |
| `twiins free personal` | Move a removed profile's folders to the Trash, after asking |
| `twiins links claim` / `release` / `status` | Turn link routing on or off, or check it |

## What a profile is

A name, a colour, a data folder and a config folder. Profiles are listed in `~/Library/Application Support/Twiins/profiles.json`.

A new profile called Acme gets two folders of its own, beside Claude's usual ones and outside Twiins:

| Folder | What lives there |
|---|---|
| `~/Library/Application Support/Claude-acme` | Sign-in and the Code tab's list of sessions |
| `~/.claude-acme` | Claude Code: sessions, history, skills, plugins and settings |

`~/.claude-acme/CLAUDE.md` tells Claude that this account's sessions and skills are in that folder, not in `~/.claude`. Twiins writes it once and never replaces a `CLAUDE.md` that is already there. If a folder with that name exists, the profile becomes `acme-2`.

A profile made from your current install, or pointed at folders you already have, uses them as they are. Twiins never moves them, never deletes them and never writes into them.

Removing a profile only takes it off the list: its folders and sessions stay. Settings › Space lists removed profiles whose folders Twiins made, to restore them or to move them to the Trash after a warning. Twiins never deletes a folder outright, and folders you already had never appear there. Twiins' own folder, `~/Library/Application Support/Twiins`, keeps only things it can make again: the app copies, the certificate that signs them and the list of profiles.

### A terminal command per profile

Every profile with its own Claude Code folder gets a command in `~/.local/bin`, named after the profile: `claude-acme` opens Claude Code on `~/.claude-acme`, so the terminal and the profile's window share sessions and skills. Plain `claude` stays as it was. Twiins never overwrites a file it did not write there, and removes its command with the profile. Add `~/.local/bin` to your `PATH` if it is not already.

### If you remove Twiins

The profile folders stay, with every session. `claude-acme` keeps working. The app copies stop being remade after Claude updates, and sign-in links go back to Claude.

## Languages

Twiins ships in English, Spanish and Portuguese. It follows the system language until one is chosen in the profiles window. Every phrase lives in `locales/`, one file per language; a test fails if a language is missing a phrase.

## Standards

- The interface follows Nielsen's ten usability heuristics.
- Code follows SOLID, KISS, DRY and Clean Code: one job per module, no app names in the core, no user-facing text outside `locales/`.
- Text colours are contrast-checked in light and dark.

## Layout

| Path | Contents |
|---|---|
| `crates/core` | Recipes, profiles, launching, finding running copies, link routing decisions |
| `crates/cli` | The `twiins` command-line tool |
| `helper` | The Swift app that receives links and delivers each to one window |
| `app` | The menu bar app (Tauri) and its profiles window |
| `recipes` | How Twiins opens Claude: its folders, launch flags and session files |
| `locales` | One file per language |

## Known limits

- Copies live in `~/Library/Application Support/Twiins/apps/` and are signed on your Mac only. After Claude updates, Twiins remakes a copy the next time that account opens, which takes a few seconds.
- A copy cannot use passkeys, security keys or Microsoft sign-in, which need Anthropic's signature. Sign in with Google or email.
- Open each account from Twiins. A copy opened straight from the Dock or Finder starts on Claude's usual folder, that is, the other account.
- Close every profile before Claude installs an update.
- The download is not signed, so macOS warns the first time it is opened outside this machine.
- Using several Claude accounts is subject to Anthropic's terms.

## Licence

MIT
