---
title: Export from Apple Mail
description: Export a mailbox from Apple Mail with Mailbox › Export Mailbox…, take the mbox file out of the exported folder, rename it and open it in Mbox Viewer.
section: getting-started
order: 6
updated: 2026-12-02
related:
  - getting-started/open-your-first-mbox
  - getting-started/export-from-gmail
  - getting-started/install-macos
faq:
  - q: How do I export a mailbox from Apple Mail?
    a: >-
      Select the mailbox in the Mail sidebar and choose **Mailbox › Export Mailbox…**. Pick a
      destination folder and confirm. Mail writes a folder named after the mailbox with `.mbox`
      added.
  - q: Why can Mbox Viewer not open the exported Name.mbox folder?
    a: >-
      The export is a folder, and Mbox Viewer opens files. The messages are in a file named `mbox`
      inside that folder, so copy that file out and rename it before you open it.
  - q: Which file do I take from the exported folder?
    a: >-
      Take the file named `mbox`, which has no extension. It holds every message of the exported
      mailbox. Leave the other files of the folder where they are.
  - q: Why do I need to rename the mbox file?
    a: >-
      Mbox Viewer opens only files whose name ends in `.mbox` or `.mbx`. The name you choose before
      the extension also becomes the mailbox name in the sidebar.
  - q: Are attachments included in an Apple Mail export?
    a: >-
      Yes. Each exported message keeps its attachments inside the file. Mbox Viewer lists them in
      the reading pane, where you can open or save each one.
  - q: Can I export a Gmail account that I use in Apple Mail?
    a: >-
      Yes, but Mail exports one mailbox at a time. Google Takeout is a better choice for Gmail, because it exports the
      whole account in one file and keeps the labels, the read state and the stars.
  - q: Does exporting remove the messages from Apple Mail?
    a: >-
      No. Export writes a copy of the mailbox and leaves the messages in Mail. Mbox Viewer then
      reads the copy without modifying it.
  - q: Can I export several mailboxes and open them all?
    a: >-
      Yes. Export each mailbox, take out each `mbox` file and give each copy its own name. Select
      all the copies in the open dialog, and Mbox Viewer indexes them two at a time.
  - q: Why does macOS ask for permission when an AI agent reads the file?
    a: >-
      macOS protects the Documents, Desktop and Downloads folders. When an MCP client reads a
      mailbox stored there, macOS asks on behalf of that client, such as Claude, and not on behalf
      of Mbox Viewer.
---

Apple Mail exports a mailbox as a folder named `Name.mbox` that contains a file named `mbox`.
Choose **Mailbox › Export Mailbox…** in Mail, copy the `mbox` file out of the exported folder,
rename the copy with a `.mbox` extension, and open it in Mbox Viewer.

## How do I export the mailbox from Mail?

1. In Apple Mail, select the mailbox in the sidebar, for example a folder named Work.
2. Choose **Mailbox › Export Mailbox…**. You can also Control-click the mailbox and pick the same
   command.
3. Choose a destination folder, for example Desktop, and confirm.

Mail creates a folder named `Work.mbox` in the destination. The messages are in the file named
`mbox` inside it.

## How do I take the mbox file out?

Mbox Viewer opens files, not folders, and it needs the file name to end in `.mbox` or `.mbx`.

1. Open the exported `Work.mbox` folder in Finder. If Finder shows it as a single item,
   Control-click it and choose **Show Package Contents**.
2. Copy the file named `mbox` to another folder. Documents is a good choice.
3. Rename the copy to `Work.mbox`. Finder asks whether you want to add the extension, and you
   confirm.
4. Open the copy in Mbox Viewer, as described in
   [Open your first mbox](/docs/getting-started/open-your-first-mbox).

One Terminal command does steps 1 to 3 at once:

```sh
cp ~/Desktop/Work.mbox/mbox ~/Documents/Work.mbox
```

> Note: The name of the copy becomes the mailbox name in the Mbox Viewer sidebar. With several
> exports, give each copy a distinct name such as `Work 2025.mbox` and `Personal.mbox`.

## What does Mbox Viewer show from an Apple Mail export?

| Element | In Mbox Viewer |
|---|---|
| Headers, text and HTML body | The reading pane shows them, with remote images blocked by default |
| Attachments | Listed in the reading pane, with **Open** and **Save…** |
| Photos inserted inline in a text message | Listed as attachments, so you can save them |
| Mailbox structure | One mbox file per exported mailbox |
| Flags and colors set in Mail | Not read. Use tags in Mbox Viewer instead |

The export carries no Gmail labels, so `label:` finds nothing in it. Classify the messages with
[tags](/docs/sort-and-classify/tags) and [virtual folders](/docs/sort-and-classify/virtual-folders).

## Where should I keep the exported file?

Keep the copy at a stable path. Mbox Viewer remembers each mailbox by its location and shows
**File not found** if the file moves. Opening the file again at its new location brings back its
tags and folders.

If you plan to let an AI agent read the mailbox, avoid `~/Documents`, `~/Desktop` and
`~/Downloads`, or allow the client in **System Settings › Privacy & Security › Files and
Folders** when macOS asks. The rest of the setup is in [Set up Claude Desktop](/docs/mcp/claude-desktop).
