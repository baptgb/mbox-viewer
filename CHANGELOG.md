# Changelog

## 0.5.1 (2026-12-02)

### New

- **Linux**: each release now offers `Mbox Viewer_<version>_amd64.AppImage` and
  `Mbox Viewer_<version>_amd64.deb` for x86_64 Linux. They are built on Ubuntu 22.04, so they need
  glibc 2.35 or later: Ubuntu 22.04, Debian 12, Linux Mint 21, Fedora 36, openSUSE Tumbleweed and
  later releases. RHEL 9, Debian 11 and Ubuntu 20.04 are too old (`version 'GLIBC_2.35' not
  found`). The `.deb`
  package depends on `libwebkit2gtk-4.1-0`, `libgtk-3-0` and `xdg-utils`, which
  `sudo apt install ./<file>.deb` installs. It puts the app in `/usr/bin/mbox-viewer` with a menu
  entry and associates `.mbox` files with it. The AppImage runs from any folder once it is made
  executable (`chmod +x`). The app keeps its data in `~/.local/share/com.mboxviewer.viewer/`
  (`$XDG_DATA_HOME/com.mboxviewer.viewer/` when that variable is set) and its logs in the `logs`
  subfolder, and the size and position of its window in `~/.config/com.mboxviewer.viewer/`.
  Attachments you open go to `$XDG_RUNTIME_DIR/com.mboxviewer.viewer/attachments/` (or
  `~/.cache/com.mboxviewer.viewer/attachments/`), a folder that only your account can read, never
  to the shared `/tmp`. Menus and shortcuts are the same as on Windows (**File › Settings…**,
  `Ctrl+,`), and the File menu has its own **Close Window** (`Ctrl+W`) and **Quit** (`Ctrl+Q`)
  items, which GTK does not provide. A double-click on a `.mbox` file whose name is not valid
  UTF-8, such as an old Latin-1 name, opens it instead of stopping the app.
- **MCP server on Linux**: the server, the copied client configurations and the Claude Desktop
  extension work on Linux. Inside an AppImage, the app runs from a temporary mount point that
  changes at each launch, so the copied configurations and the exported extension use the
  `.AppImage` file itself. Each release also attaches `Mbox Viewer_<version>_linux.mcpb`, whose
  server is the plain executable and needs the WebKitGTK 4.1 libraries on the computer. An
  extension exported from the AppImage holds the AppImage file (about 100 MB) and needs FUSE 2.
  An AppImage on removable media (`/media/`, `/run/media/`) gets the same warning as a Mac app
  run from a disk image, and the export refuses it.
- **Command line**: the app executable lists, searches and reads the mailboxes indexed by the app
  from a terminal, without opening a window, even while the app is open.
  `--list-mailboxes` prints each mailbox with its id, kind, status, message count, date range and
  path. `--search <mailbox> [<query>]` searches one mailbox with the query language of the app,
  with `--limit` (1 to 1000, default 50), `--offset` and `--sort`. `--message <mailbox> <id>`
  prints the headers, the attachment list and the text of a message (`--max-chars` cuts it), and
  `--thread <mailbox> <id>` prints its thread. `--labels <mailbox>` and
  `--tags-and-folders <mailbox>` list the labels, tags and folders with their counts (every label,
  without the 100-label limit of the MCP tool). `<mailbox>` is the id, the name or the start of
  the name, without regard to case or to how accents are encoded in the file name. `--json` prints
  the same JSON as the matching MCP tool, and `--help` and `--version` print the usage and the
  version. Exit code 0 means success (a search that finds nothing included), 1 a mailbox or
  message not found, a mailbox not ready or unreadable tags and folders, 2 a wrong command line,
  3 an unreadable data folder and 4 an output that cannot be written. Errors go to standard error
  and leave standard output empty, and search warnings go to standard error with or without
  `--json`.

### Changes

- **Unknown flags no longer open the app**: when the first argument starts with `--` and is not a
  command of the app, the executable prints a usage error and exits with code 2 instead of opening
  a window. A file path as the first argument still opens the app as before.

### Fixes

- **Opened attachments are private on every system**: the temporary copy of an attachment you
  open is now readable by your account only (mode 0600 in a 0700 folder on macOS and Linux), and
  the app refuses a temporary folder that is a symbolic link or belongs to another account
  instead of writing through it. Atomic writes never follow an entry planted at their temporary
  name.
- **The "temporary location" messages** of the MCP settings now also tell Linux users where to
  move the app.

### Good to know

- **The Linux files are not signed**: check them against the `SHA256SUMS.txt` file of the release.
  The release workflow now writes that file over the files of every platform, Linux included.
  The AppImage needs FUSE 2 (`libfuse2`, or `libfuse2t64` on Ubuntu 24.04); without it, start the
  AppImage with `--appimage-extract-and-run`. If the window stays blank with some graphics
  drivers, start the app with `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
- **The command line only reads**: it never indexes a file and never changes the mailbox list, the
  settings, the tags, the folders or the logs, and it writes nothing to the MCP audit log. Open and
  index each mailbox in the app first. It reads the data folder of the app directly under your
  account, so it needs no MCP token and sees every mailbox of the sidebar, shared with agents or
  not. On Windows the executable is a windowed program: an interactive `cmd.exe` does not wait for
  it, so run it with `start "" /wait "<path>" ...` and read `%ERRORLEVEL%`, and in PowerShell use
  `Start-Process -Wait -PassThru -NoNewWindow -RedirectStandardOutput`. The command line reference
  gives both forms.

## 0.5.0 (2026-12-02)

### New

- **Open .eml files**: a single `.eml` file (one message in the standard email format, without an
  mbox envelope) opens as a mailbox named after the file. Several `.eml` files picked or dropped
  together become one mailbox named after their common parent folder. The sidebar shows the number
  of files next to that name, for example "archive (3 files)", so it is not confused with the whole
  folder. Files whose only common folder is the root of a disk, or that sit on different Windows
  drives, are refused with an error that asks for files from a single folder. A folder dropped
  together with the files opens as its own mailbox, even when its name ends in `.eml`.
- **Open Apple Mail .emlx files**: a single `.emlx` file opens the same way. The app reads the byte
  count on the first line and the message that follows, and ignores the property list at the end
  (flags and colors set in Mail are not read). When the byte count is wrong, the message ends where
  the property list starts and the file is counted as an error. A count of zero is refused.
- **Open a folder**: click **Open a folder of .eml files** (welcome screen, or the arrow next to
  **Open**), choose **File › Open Folder…** (`⌘⇧O` / `Ctrl+Shift+O`) or drop a folder onto the
  window. Every `.eml` and `.emlx` file inside it, subfolders included, opens in the order of
  their paths as one mailbox named after the folder. Hidden
  files and folders are skipped, including folders hidden by macOS such as `~/Library`, so opening
  the home folder does not import the Apple Mail store. Files with other extensions are skipped
  too. A symbolic link that leads out of the folder is not followed. A subfolder that cannot be
  read counts as an error instead of disappearing silently. A folder with no mail file is refused
  with an error. A folder with more than 500,000 mail files ends in an error and nothing is
  imported. Files are read one at a time, so a large folder is never held in memory. The folder is
  listed inside the indexing job, so the progress bar and **Cancel** work from the start, and the
  app starts without walking the folders it already knows.
- **Open an Apple Mail export directly**: dropping the `Name.mbox` folder written by **Mailbox ›
  Export Mailbox…** opens the `mbox` file inside it, and the mailbox is named after the folder.
- **Same features as an mbox file**: search, tags, virtual folders and the MCP server work on these
  mailboxes unchanged.

### Good to know

- **The source is imported**: the app writes the messages into an mbox file of its own,
  `imports/<mailbox id>.mbox` in its data folder, then indexes that copy. Each message gets a
  standard `From ` envelope line with the sender (or `MAILER-DAEMON` when there is none) and the
  `Date` header (or the modification date of the file when the header is missing). Body lines
  that start with `From ` are escaped with `>` following the mboxrd convention. The copy takes
  about as much disk space as the mail files, and twice that while a reindex writes the new copy.
  The `.eml` and `.emlx` files are only read. **Cancel**, **Remove from list** and **Reindex** stop
  the import within a fraction of a second, even in the middle of a very large file, whose progress
  is shown as it is copied.
- **Changes to the source**: the mailbox shows **File changed** when an `.eml` or `.emlx` file
  changes size or modification date, checked like an mbox file at startup, on opening and each
  time a message is read. A folder is checked in the background after startup and after opening,
  and again by a search at most once a minute: it shows **File changed** when its number of mail
  files, their total size or the newest modification date changes, and an error when no mail file
  is left or when it grows past 500,000 files. Opening a changed folder again imports it again.
  **Reindex** imports the source again. Tags and virtual folders stay on their messages because
  they are tied to the Message-ID.
- **Remove from list** deletes the imported copy along with the index. The source files stay where
  they are.

## 0.4.1 (2026-12-02)

### New

- **Claude Desktop extension**: **Settings › MCP server (AI agents) › Export the Claude Desktop
  extension** saves a `.mcpb` bundle ([MCP Bundles](https://github.com/modelcontextprotocol/mcpb))
  holding a copy of the app executable, a manifest and an icon. Double-click it to install Mbox
  Viewer in Claude Desktop, then paste the access token into the form Claude Desktop shows (a new
  **Copy token** button copies it alone). The token is never written into the bundle: Claude
  Desktop asks for it as a sensitive setting. No configuration file to edit. The section now
  shows these steps under **Connect a client**; the configuration copy buttons moved under
  **Other ways to connect**. On Windows, an app folder whose path cannot be written in a command
  line still allows the export. On macOS, the export asks you to move the app to the Applications
  folder first when it runs from a quarantined download, a disk image or an external disk. Any
  valid file name works, and a temporary file left by an export that was force quit is cleaned up
  by the next export to the same folder.
- **Bundles on every release**: the release workflow runs the freshly built executable with the
  new `--export-mcpb <path>` option and attaches `Mbox Viewer_<version>_macos.mcpb` and
  `Mbox Viewer_<version>_windows.mcpb` to the GitHub release, next to the installers (and
  uploads them as workflow artifacts on manual runs). `scripts/package.sh` exports the macOS
  bundle into `release/` and lists `.mcpb` files in `SHA256SUMS.txt`. The option never replaces
  an existing file, even one created while the bundle is being written, refuses a path ending in
  a separator before writing anything, and prints the bundle path with `..` and symbolic links
  resolved.

### Fixes

- **Claude Desktop instructions**: the README and the website now give the current menu path
  for the manual method (**Settings › Desktop App › Extensions › Manage › Local MCP Server ›
  Edit Config**) and explain that `mcpServers` is a top-level key to add next to the existing
  keys of `claude_desktop_config.json`, with a before and after example. The extension is now
  the recommended method, and the troubleshooting table covers a bundle refused by macOS and a
  token asked again after an update.

## 0.4.0 (2026-12-02)

### New

- **Local MCP server**: an AI agent on your computer (Claude Desktop, Claude Code, Cursor or any
  MCP client) can search the mailboxes you share with the same query language, read messages
  and threads, and list labels, tags and folders. The client starts the app executable in
  `--mcp` mode and talks to it over stdio: no window, no network port, and it only reads what
  the app has already indexed. Thirteen tools (`list_mailboxes`, `search_messages`, `get_message`, `get_thread`,
  `list_labels`, `list_tags_and_folders`, `suggest_senders`, `create_tag`, `set_message_tags`,
  `create_folder`, `add_to_folder`, `remove_from_folder`, `save_attachment`), one resource per
  shared mailbox (`mbox://<mailbox id>`) and a resource template for its messages
  (`mbox://<mailbox id>/messages/<id>`).
- **Settings › MCP server (AI agents)**: off by default. Turn it on, tick the mailboxes the agent may see,
  optionally allow changes (tags and folders) and choose the only directory where attachments may
  be saved, then copy a ready-made configuration for Claude Desktop, Claude Code or any other
  client. A button regenerates the access token (which revokes every client) and another one
  shows the audit log.
- **Security by default**: the token comes from the operating system's random generator, is
  owned by the app (the interface cannot choose it), is compared in constant time and is passed
  in the `MBOX_VIEWER_MCP_TOKEN` environment variable rather than on the command line. Turning
  the server off or unticking a mailbox applies to the agent's next call. Answers are bounded
  (at most 50 search results per page, 20 by default, 20,000 characters of text per message,
  50 messages per thread),
  contain no raw HTML and no attachment content. Every call is appended to `mcp-audit.jsonl` in
  the logs folder, never with message content. An unreadable settings file means the server is
  off, and `settings.json` is now readable by your account only on macOS.
- **App and agent side by side**: the app and the agent can tag and file messages at the same
  time; each one reloads the annotations file when the other has changed it, under a file lock.
- README and website: a new "Use it from an AI agent (MCP)" section with the client
  configurations, the tool list, the limits, the security model and troubleshooting.

## 0.3.1 (2026-12-02)

### Fixes

- **Sidebar selection**: clicking a label, a tag or a folder no longer accumulates terms in the
  search query (which filtered with an AND). A plain click now shows only that item (the query
  becomes `label:"Inbox"`, `tag:"Client Atlas"` or `folder:"Trips"`), and clicking the item that
  is already the whole query clears it. `⌘`/`Ctrl`+click or `Shift`+click (or `Enter`/`Space`
  with the modifier held) toggles the item in the current query and keeps the rest, to combine
  several items (AND). Labels, tags and folders behave identically, and every item present in
  the query is shown as pressed. The help dialog and the README describe the new behaviour.

## 0.3.0 (2026-12-02)

### New

- **Language setting**: the interface is available in English and French. A new Settings panel
  (gear button in the top bar, **Preferences…** `⌘,` on macOS, **File › Settings…** `Ctrl+,` on
  Windows) lets you pick English, Français or the system language (the default). The change
  applies at once, including dates, numbers, the native menus and the native dialogs, and is
  stored in `settings.json`. The panel also gathers the reading pane and remote images options.
- **Structured backend messages**: errors, search warnings and mailbox status reasons now carry
  a stable code and named parameters (`docs/messages.md`). The interface translates them by code
  instead of matching English text, and falls back to the English text for messages without a
  code.

### Changes

- Message list: the separator between the subject and the preview is now a middle dot (` · `)
  instead of a dash.
- Errors shown in the message list, the reading pane and the raw source view are translated like
  the other errors.

## 0.2.0 (2026-12-01)

### New

- **Tags**: a name and one of 16 colors, several per message. Dots in the list, chips in the
  reading pane, a "Tags" section in the sidebar with counters.
- **Virtual folders**: a message can be in several folders. "Save to folder ▾" adds every result
  of a search (up to 500,000), then you complete the folder through right-click or drag and drop.
  The folder remembers its original query, which can be run again.
- Search operators `tag:"Name"` and `folder:"Name"`, combinable and negatable (`-tag:`).
- Multi-select (`⌘`/`Ctrl`+click, `Shift`+click, `⌘A`/`Ctrl+A`), context menus on messages,
  tags and folders (keyboard accessible), `t` shortcut for tags.
- Annotations stored separately (`annotations/<mailbox>.json`, atomic write) and tied to the
  Message-ID: they survive reindexing. A corrupt file is set aside (`.bak-<date>`) instead of
  being overwritten.
- One-click copy of any displayed address; a `mailto:` link copies the address; `http(s)` links
  open in the browser, including from the HTML body on macOS.

### Fixes (follow-ups from the adversarial review)

- HTML body links (SEC-6): the webview can no longer open a window. `http(s)` goes to the system
  browser, `mailto:` is passed to the interface, everything else is refused.
- "Save attachment" (SEC-10): the native dialog is opened by the backend, which no longer
  accepts a path coming from the webview.
- Concurrent indexing limited to 2 (CONC-5): the next ones are shown as "Queued" and stay
  cancellable.
- Messages deleted by Thunderbird but still present in a non-compacted folder
  (`X-Mozilla-Status`): they are no longer indexed (MBX-5).
- Messages larger than 64 MiB (MBX-8): only their beginning is indexed and displayed, with a body
  cut at 8 MiB and marked `[… content truncated …]`. The raw source and the attachments always
  read the whole message.
- Cancelled or failed indexing on Windows (WIN-3): the partial index is released before being
  deleted.
- Attachments: a part marked `inline` but not displayed in the body is now listed.
- Interface: the initial focus of menus is fixed (Esc no longer closes the message together with
  the menu), and the inline creation form scrolls back into view.
- `tag:`, `-tag:`, `folder:`, `-folder:` views (FE2-1): after removing or adding a tag, or adding
  a message to a folder, the list is refreshed in place (selection and scroll position kept). No
  more skipped messages while scrolling, and rows that no longer match disappear.
- HTML body `mailto:` link on Windows (SEC2-1): the copied address no longer contains a line
  break or an invisible character, and its length is bounded (2,048 bytes). This rule applies to
  every copied address.
- "Save to folder › New folder…" (FE2-2): the suggested name is accepted as is. No more quotation
  marks; for a single-term query, it is the name of the tag or label.
- Message context menu from the keyboard (FE2-3): `Shift+F10` or the Menu key. Focus returns to
  the list when the menus and the tag picker close.
- Tag or folder name errors (duplicate, quotation marks, length…) translated into English
  (FE2-4).
- Dialogs (FE2-5): `Tab` stays inside the dialog, and `Esc` closes it even if focus has left it.
- New tag or folder created but impossible to apply (FE2-6): the dialog says so, and "Retry" only
  retries the application (no more "already exists").
- Tag and folder counters reloaded after reindexing a modified file (FE2-7).
- Context menus and the tag picker close when the page behind them is scrolled (FE2-8).
- Index from a previous format or interrupted indexing (LC-1): the real reason is shown
  ("Index to rebuild") instead of "File modified". The rebuild starts as soon as the mailbox is
  opened.
- Messages without a Message-ID (drafts, notifications…) (ANN-R1): their tags and folders stay on
  the right message when the file changes (message added at the top, deletion, compaction by
  Thunderbird). They were tied to the position of the message in the file and could silently move
  to another message. Annotations of this kind already set are taken over if the file has not
  changed since, otherwise set aside (never reassigned).
- Moved or renamed archive (ANN-R2): reopening the file at its new location restores its tags and
  folders. Removing a mailbox no longer deletes its annotations: they are set aside and come back
  if the same file is reopened.
- Renaming a tag or a folder updates the folders' stored queries (ANN-R3): "Run the original
  search again" stays correct.
- Tagging or filing a message stays fast with many annotations (ANN-R4): annotations file twice
  as compact, and an action with no effect no longer writes anything.
- End of a reindexing (ANN-R5): tagging, filing or searching while the index is being swapped
  waits a few milliseconds instead of failing ("is not ready").
- Messages whose Message-ID is shared by thousands of others (SEC2-3): the first search and each
  tag no longer block the mailbox for seconds.
- HTML body `mailto:` link on macOS (SEC2-2): invisible or bidirectional override characters are
  removed from the address before the toast and the copy.
- Interface permissions reduced to the strict minimum (SEC2-4): opening `http(s)` links only,
  file open dialog, text copy.
- Messages larger than 64 MiB (LC-2): every attachment is listed and can be saved, even those
  located after the first 64 MiB (up to 256 MiB), with its real size; the display truncation is
  reported to the interface.
- Mailboxes waiting for indexing (LC-3): they start in the order they were opened.
- "Save As", open confirmation and "Open…" dialogs (LC-4): attached to the window (sheet on
  macOS), they can no longer be stacked.

### Good to know

- The index format changes (version 4): every already indexed mailbox is rebuilt automatically
  the first time it is opened (the file is not reread elsewhere).
- Message identifiers are no longer necessarily contiguous (deleted Thunderbird messages).
