<p align="center"><img src="docs/icon.png" width="96" alt="Twiins icon"></p>

<h1 align="center">Twiins</h1>

<p align="center"><b>Two Claudes, one Mac.</b><br>Keep your work and personal Claude accounts open side by side, each with its own chats, sessions and settings.</p>

<p align="center">
  <a href="https://github.com/dguzt/twiins/releases/latest"><img src="https://img.shields.io/github/v/release/dguzt/twiins?label=version" alt="Latest version"></a>
  <img src="https://img.shields.io/badge/macOS-12%2B-black?logo=apple" alt="macOS 12 or later">
  <img src="https://img.shields.io/badge/Apple%20silicon-arm64-555" alt="Apple silicon">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/dguzt/twiins" alt="MIT licence"></a>
</p>

<p align="center"><img src="docs/hero.png" width="720" alt="The Cmd-Tab switcher showing two Claude icons, one with a blue W for Work and one with an orange P for Personal."></p>

<p align="center">
  <a href="https://github.com/dguzt/twiins/releases/latest/download/Twiins.dmg"><b>Download for Mac</b></a> ·
  <a href="https://twiins.danielguzman.io/">Website</a> ·
  <a href="https://twiins.danielguzman.io/how-it-works/">How it works</a>
</p>

Free and open source. For Apple silicon Macs with macOS 12 or later. Windows is planned.

## How to use it

1. **Install.** Open `Twiins.dmg` and drag Twiins to Applications.
2. **Set up your accounts.** Twiins finds the ones already on your Mac. Choose which one stays in your Claude, and add the others with a name and a colour.
3. **Open the other one and sign in.** A new Claude window opens. Sign in with your other account.

Each extra account gets its own letter on the Claude icon, so the Dock and Cmd-Tab tell them apart. Keep it in the Dock if you like: it opens on its own account from there too.

To come back later, click the Twiins icon in the menu bar and choose "Accounts".

<p align="center"><img src="docs/screenshot.png" width="420" alt="The Twiins window with two Claude accounts, Work in the original Claude and Personal, both open."></p>

## Is it safe?

- **Does Twiins see my password?** No. You sign in inside Claude, as always.
- **Does it send anything anywhere?** No. It only checks GitHub for new versions of Twiins.
- **Does it change Claude?** No. Your installed Claude stays as it is. Extra accounts open from a local copy.
- **Can I lose my sessions?** Twiins never deletes an account's folders. Removing an account, or Twiins itself, leaves them on your Mac.
- **What about earlier sessions?** They stay in your Claude. Those of an extra account can be copied to it, with both windows closed and a backup first.

See [what Twiins makes on your Mac](https://twiins.danielguzman.io/how-it-works/) and [how to uninstall it](https://twiins.danielguzman.io/uninstall/).

## Good to know

- With two or more accounts, sign-in links pass through Twiins. If several are open, it asks which one the link is for. You can switch that off.
- If you use Claude Code in the terminal, `claude` opens the original account and `claude-<name>` opens an extra one.
- Sign in with Google or email. Passkeys, security keys and Microsoft sign-in don't work in the extra copies.
- Close every account before Claude installs an update.
- Using several Claude accounts is subject to Anthropic's terms.

## Developers

Twiins is Rust, Tauri and a little Swift. To build it, use the command-line tool or contribute, see [CONTRIBUTING.md](CONTRIBUTING.md).

---

Not affiliated with Anthropic. Claude and its icon belong to them. MIT licence.
