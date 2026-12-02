# Mbox Viewer

[![Platform: macOS | Windows](https://img.shields.io/badge/platform-macOS%20%7C%20Windows-blue)](#works-on)
[![Latest release](https://img.shields.io/github/v/release/baptgb/mbox-viewer?include_prereleases)](https://github.com/baptgb/mbox-viewer/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE)

**Mbox Viewer does one thing well, and only one: open, search and sort an mbox file.**
Everything else is out of scope on purpose: no sending, no accounts, no sync, no cloud.

A desktop app for macOS and Windows. It indexes `.mbox` archives on your computer (including
multi-GB Gmail Takeout exports) and gives you instant, Gmail-style search over them. The `.mbox`
file is never modified.

**Works on:** macOS 10.15+ (Intel and Apple Silicon) and Windows 10/11 (x64).
**Website:** [baptgb.github.io/mbox-viewer](https://baptgb.github.io/mbox-viewer/)
**Download:** [GitHub Releases](https://github.com/baptgb/mbox-viewer/releases).

## Screenshots

![Inbox with a message open](docs/screenshots/main.png)

![Search with operators and highlighted results](docs/screenshots/search.png)

![Context menu, tags and virtual folders](docs/screenshots/tags-folders.png)

![Dark theme](docs/screenshots/dark.png)

## Why

Mail archives end up as `.mbox` files: a Gmail Takeout, an old Thunderbird profile, an Apple
Mail export. Opening one usually means importing it into a full mail client, with accounts,
sync and a mailbox you did not want. Mbox Viewer opens the file as a read-only archive, indexes
it once, and lets you find and classify messages. It does not send mail, does not connect to
any server and does not store anything outside your computer.

- Persistent index: reopening an already indexed mbox is instant (reindexing is offered when
  the file has changed).
- Full-text search with Gmail operators, accent and case insensitive, with highlighted snippets.
- Reading: headers, Gmail labels, text or HTML body, attachments (open or save), raw source,
  messages of the same thread.
- Tags and virtual folders to classify the archive without touching the file.
- Interface in English or French (follows the system language), automatic light and dark theme.

## Works on

| Platform | Versions | Installer |
|---|---|---|
| macOS | 10.15 Catalina or later, Intel and Apple Silicon (universal binary) | `Mbox Viewer_<version>_universal.dmg` |
| Windows | 10 and 11, x64 | `Mbox Viewer_<version>_x64-setup.exe` |

Both installers are attached to each release on the
[GitHub Releases page](https://github.com/baptgb/mbox-viewer/releases), with a `SHA256SUMS.txt`
file.

## Install

The builds are **not signed** with an Apple Developer ID or a Windows Authenticode certificate,
so both systems warn you on first launch.

### macOS

1. Open `Mbox Viewer_<version>_universal.dmg` and drag **Mbox Viewer** into **Applications**.
2. The app is signed ad hoc only, so Gatekeeper blocks the first launch. Pick one:
   - Terminal (recommended, especially if macOS says the app "is damaged"):
     ```sh
     xattr -cr "/Applications/Mbox Viewer.app"
     ```
   - or right-click (Control-click) the app, then **Open**, then **Open** (macOS 14 and earlier);
   - or, after a first attempt to open it, **System Settings › Privacy & Security › Open Anyway**
     (macOS 15 and later).

   Later launches work normally.

### Windows

1. Run `Mbox Viewer_<version>_x64-setup.exe`. It installs for the current user, without
   administrator rights.
2. The installer is unsigned, so Windows SmartScreen shows "Windows protected your PC". Click
   **More info**, then **Run anyway**.
3. The **WebView2** runtime (already present on Windows 11 and most Windows 10 installs) is
   downloaded by the installer if it is missing: an Internet connection is needed in that case.

On both systems, `.mbox` files are associated with the app: double-click one to open it.

## Open an mbox

Use the **Open** button, **File › Open…** (`⌘O` / `Ctrl+O`), drag and drop onto the window, or
double-click a `.mbox` file. Accepted extensions: `.mbox` and `.mbx`. A progress bar is shown
while indexing, and indexing can be cancelled. Several mailboxes can be open at once; they are
listed in the sidebar.

Where mbox files come from:

- **Gmail (Google Takeout)**: export "Mail" from [takeout.google.com](https://takeout.google.com).
  The archive contains one `.mbox` file (for example `All mail Including Spam and Trash.mbox`).
  Gmail labels are kept and searchable with `label:`, `is:` and `in:`.
- **Thunderbird**: each folder is an mbox file without extension in the profile folder
  (`Mail/` or `ImapMail/`, next to a `.msf` file you can ignore). Copy the file, add the `.mbox`
  extension (for example `Inbox` becomes `Inbox.mbox`) and open the copy. Messages deleted but
  not yet compacted are skipped.
- **Apple Mail**: **Mailbox › Export Mailbox…** creates a folder named `Name.mbox` that contains
  a file named `mbox` without extension. Copy that file out, rename it (for example `Name.mbox`)
  and open the copy.

## Search

Several terms are all required (implicit AND). Use `OR` (or `|`) for alternatives, `-` to
exclude, parentheses to group, `"…"` for an exact phrase and `word*` for a prefix. Search is
**accent and case insensitive**: `reunion` finds "Réunion".

| Operator | Example |
|---|---|
| `from:` `to:` `cc:` `bcc:` | `from:alice`, `to:bob@example.com` |
| `subject:` `body:` | `subject:"meeting notes"` |
| `has:attachment`, `filename:` | `has:attachment`, `filename:pdf`, `filename:invoice` |
| `label:`, `is:`, `in:` | `label:Projects/Atlas`, `is:unread`, `is:starred`, `in:sent` |
| `after:` `before:` | `after:2024/01/01 before:2024/07/01` |
| `older_than:` `newer_than:` | `newer_than:7d` (`d` days, `w` weeks, `m` 30-day months, `y` years) |
| `larger:` `smaller:` | `larger:5M`, `smaller:500K` (integers; `K`, `M`, `G` are powers of 1024) |
| `thread:` | messages of the same thread |
| `tag:` `folder:` | `tag:"Atlas client"`, `folder:Invoices -tag:paid` |

Date formats for `after:` and `before:`: `YYYY/MM/DD`, `YYYY-MM-DD`, `DD/MM/YYYY` (day first,
so `12/03/2024` is 12 March), `YYYY/MM` and `YYYY`. Dates are in local time; `after:` is
inclusive and `before:` is exclusive. An unknown operator is searched as text and flagged with a
warning. The chevron in the search bar opens an advanced search form that writes this syntax for
you, and `?` shows the operator help.

## Sort and classify

Each mailbox has its own **tags** and **virtual folders**, listed in the sidebar under the labels
with their message counts.

- **Tags**: a name and one of 16 colors. A message can carry several tags (dots in the list,
  chips in the reading pane). Create one with the **+** of the Tags section, or from the **Tags**
  submenu of a message's context menu (**New tag…**).
- **Virtual folders**: a set of messages; a message can be in several folders. After a search,
  **Save to folder ▾** adds **all** results (not only the loaded page, up to 500,000 messages) to
  an existing or new folder. The folder remembers its original query, but its content is frozen:
  it is not re-evaluated.
- **Multi-select**: `⌘`/`Ctrl`+click to add a message, `Shift`+click for a range, `⌘A` / `Ctrl+A`
  for all loaded messages.
- **Drag and drop**: drag one or several messages onto a folder or a tag in the sidebar.
- **Context menus**: right-click a message (or press `Shift+F10` or the Menu key) to apply tags,
  add to a folder, remove from the folder being viewed, or copy the sender address. Right-click a
  tag or folder in the sidebar to rename it, change its color, run the original search again or
  delete it (after confirmation; messages are not touched).
- **Find**: clicking a tag or folder runs `tag:"Name"` / `folder:"Name"`, which combine with every
  other operator. Renaming a tag or folder updates the stored queries that mention it.
- **Select or combine**: a click on a label, tag or folder shows only that item (click it again to
  show everything); `⌘`/`Ctrl`+click or `Shift`+click combines several of them (AND).
- **Names**: at most 60 characters, unique per mailbox (case insensitive), without quotation marks
  so they can be written as `tag:"…"`.

Annotations are stored **outside the mbox file and outside the index**, in
`annotations/<mailbox id>.json` (see [Data locations](#data-locations)). A message is identified
by its **Message-ID** header (or, without one, by a fingerprint of its content), so tags and
folders **survive reindexing**, even when the file was modified or messages were added before it.
Moving or renaming the archive keeps them too. Limits: messages that share a Message-ID (or have
identical content) share their annotations; tags and folders are neither shared between mailboxes
nor exportable; they can be created during the first indexing but only applied once the mailbox
is ready.

## Settings and language

Open **Settings** with the gear button in the top bar, **Mbox Viewer › Preferences…** (`⌘,`) on
macOS, or **File › Settings…** (`Ctrl+,`) on Windows. Settings hold the interface language and
two reading preferences (reading pane, remote images).

**Language**: the app is available in English and French. By default it follows the system
language (French when the system is set to French, English otherwise); pick **English** or
**Français** in Settings to override it. The change applies at once to the whole app, including
the native menus and dialogs, and is remembered in `settings.json`.

## Privacy

- **Local only**: everything happens on your computer. The app has no account, no telemetry, no
  update check and makes no network connection of its own.
- **Remote images blocked**: images loaded from the Internet in HTML emails (often used as
  tracking pixels) are blocked by default; **Show images** loads them for the message being read,
  **Always show images** turns blocking off.
- **No scripts**: HTML emails are sanitized and rendered in a sandboxed frame where scripts never
  run.
- **Links**: `http(s)` links open in your default browser only when you click them; a `mailto:`
  link copies the address; other links are ignored.
- Attachments you open are written to a temporary folder and marked as downloaded (macOS
  quarantine, Windows Mark-of-the-Web). Executables are refused.

## Keyboard shortcuts

| Key | Action |
|---|---|
| `/` | Go to search |
| `j` / `k` or `↓` / `↑` | Next or previous message |
| `Enter` | Open the selected message |
| `Esc` | Close the message or dialog |
| `⌘O` / `Ctrl+O` | Open an `.mbox` file |
| `⌘,` / `Ctrl+,` | Open Settings |
| `⌘A` / `Ctrl+A` | Select all loaded messages |
| `⌘`/`Ctrl`+click, `Shift`+click | Add to the selection, select a range |
| `t` | Tag the selection |
| `Shift+F10` or Menu key | Context menu of the selection |
| `?` | Search and shortcut help |

## Data locations

| What | macOS | Windows |
|---|---|---|
| Mailbox registry and indexes | `~/Library/Application Support/com.mboxviewer.viewer/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\` |
| Tags and virtual folders | same folder, `annotations/` | same folder, `annotations\` |
| Settings (language) | same folder, `settings.json` | same folder, `settings.json` |
| Logs | `~/Library/Logs/com.mboxviewer.viewer/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\logs\` |
| Opened attachments (temporary) | system temporary folder, `mbox-viewer-attachments/` | `%TEMP%\mbox-viewer-attachments\` |

`.mbox` files are never modified. Indexes can always be rebuilt (a new version of the app may
rebuild them on first launch); annotations cannot, so back up the `annotations` folder if you
care about them. Removing a mailbox from the sidebar deletes its index; its annotations are set
aside in `annotations/removed/` and come back if the same file is opened again.

**Uninstall**: on macOS, delete `/Applications/Mbox Viewer.app`, then the folders above. On
Windows, use **Settings › Apps › Mbox Viewer › Uninstall**, then delete
`%LOCALAPPDATA%\com.mboxviewer.viewer\`.

## Build from source

Stack: [Tauri 2](https://tauri.app) + Rust (`src-tauri/`: mbox splitting and parsing, query
language, [tantivy](https://github.com/quickwit-oss/tantivy) index) and React 19 + TypeScript +
Vite (`src/`). Design notes: [design spec](docs/superpowers/specs/2026-12-01-mbox-viewer-design.md),
[annotations spec](docs/superpowers/specs/2026-12-01-annotations-design.md),
[interface contracts](docs/contracts.md), [backend messages](docs/messages.md).

**Prerequisites**: Node 22, Rust stable (through `rustup`), the
[Tauri 2 system prerequisites](https://tauri.app/start/prerequisites/), then `npm install`.

| What | Command |
|---|---|
| App in development mode | `npm run tauri dev` |
| Interface only, in the browser (mock data) | `npm run dev`, then http://localhost:1420 |
| Rust tests / lint | `cd src-tauri && cargo test` / `cargo clippy --all-targets -- -D warnings` |
| Frontend tests / types | `npx vitest run` / `npx tsc --noEmit` |
| E2E tests (Playwright, mock mode) | `npm run e2e` |
| macOS installer (universal) | `npm run tauri build -- --target universal-apple-darwin` |
| Windows installer (cross-compiled from macOS) | `npm run tauri build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis` |

### Installers from macOS: `scripts/package.sh`

`scripts/package.sh [mac|win|all]` builds the installers and copies them to `release/`, with a
`SHA256SUMS.txt` file:

- **macOS**: universal `.app` (`aarch64` + `x86_64`), then a `.dmg` built with `hdiutil`.
  Prerequisite: `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
- **Windows (cross-compiled)**: NSIS `.exe` installer. Prerequisites:
  `rustup target add x86_64-pc-windows-msvc`, `cargo install cargo-xwin`,
  `brew install nsis llvm` (with `/opt/homebrew/opt/llvm/bin` on the `PATH`).

### GitHub Actions

- [`ci.yml`](.github/workflows/ci.yml): on every push to `main` and every pull request, on
  macOS: frontend build, `cargo test`, `cargo clippy -D warnings`, `tsc` and `vitest`.
- [`release.yml`](.github/workflows/release.yml): on a `vX.Y.Z` tag, builds the universal macOS
  `.dmg` and the Windows NSIS `.exe` on native runners and attaches them to the GitHub release
  of that tag (created as a draft if needed). Started by hand, it only uploads the bundles as
  workflow artifacts. `scripts/package.sh` builds the same installers on a Mac.

## License

[MIT](LICENSE), Copyright (c) 2026 Baptiste Gouby.
