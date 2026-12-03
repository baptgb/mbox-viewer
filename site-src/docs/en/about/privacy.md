---
title: Privacy and offline use
description: Mbox Viewer works offline and keeps your mail on your computer. See what it stores, what it blocks and what an AI agent can read.
section: about
order: 1
updated: 2026-12-03
related:
  - mcp/permissions
  - reading/attachments
  - reading/reading-pane
  - about/limits
  - search/meaning-search
faq:
  - q: Does Mbox Viewer send my emails anywhere?
    a: >-
      No. Mbox Viewer makes no network connection of its own, except the download of the meaning
      search model when you start it. It has no account, no telemetry and no update check, and it
      reads your `.mbox` files on your computer only.
  - q: Does Mbox Viewer modify my mbox file?
    a: >-
      No. The app opens the file read-only. The index, the tags and the virtual folders live in the
      data folder of the app.
  - q: Why are images missing from some HTML emails?
    a: >-
      Mbox Viewer blocks remote images by default, because a sender can use them to learn that you
      opened the message. Click **Show images** to load them for the message you read, or **Always
      show images** to stop blocking them.
  - q: Can an email run code in Mbox Viewer?
    a: >-
      No. HTML emails are cleaned and shown in a sandboxed frame where scripts never run. Links open
      in your browser only when you click them.
  - q: Can Mbox Viewer open a dangerous attachment?
    a: >-
      The app refuses to open executables, scripts, installers and disk images directly, so save
      them first if you need them. It asks for a confirmation before it opens archives, documents
      with macros and HTML files.
  - q: What does an AI agent see of my mail?
    a: >-
      An agent sees nothing until you turn on the MCP server and tick a mailbox. It then reads the
      ticked mailboxes only, and what it reads is sent to its model provider like any file you give
      it.
  - q: Do the log files contain my emails?
    a: >-
      No. The logs never contain message bodies or attachments. The MCP audit log records the
      tool, the mailbox and a summary of the arguments, which can include the search query.
  - q: How do I delete every trace of my mail from the app?
    a: >-
      Remove the mailbox from the sidebar to delete its index, then delete the data folder and the
      logs folder of the app. Your `.mbox` file stays where it is.
  - q: What does the download of the meaning search model reveal?
    a: >-
      It reveals the IP address of your computer and the names of the two model files to Hugging
      Face. The request carries no cookie and no account, and nothing about your mail is sent.
  - q: Is my mail encrypted on disk?
    a: >-
      No. Mbox Viewer adds no encryption of its own. The index and the annotations are as protected as
      the rest of your user folder, so use FileVault on macOS or BitLocker on Windows for disk
      encryption.
---

Mbox Viewer keeps your mail on your computer. The app has no account, no telemetry and no update
check. It makes no network connection of its own, except the download of the meaning search model
when you start it. It reads `.mbox` files read-only and writes
its index, settings, tags and virtual folders to a data folder in your user account. Remote images
are blocked and scripts in emails never run. An AI agent can read your mail only after you turn on
the MCP server and tick a mailbox.

## What does the app store, and where?

| What | macOS | Windows |
|---|---|---|
| Mailbox list and indexes | `~/Library/Application Support/com.mboxviewer.viewer/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\` |
| Tags and virtual folders | `annotations/` in the same folder | `annotations\` in the same folder |
| Settings and the MCP token | `settings.json` in the same folder | `settings.json` in the same folder |
| Meaning search model, when installed | `models/` in the same folder | `models\` in the same folder |
| Prepared data for meaning search | `vectors.bin` in the index folder of each mailbox | `vectors.bin` in the index folder of each mailbox |
| Logs and the MCP audit log | `~/Library/Logs/com.mboxviewer.viewer/` | `%LOCALAPPDATA%\com.mboxviewer.viewer\logs\` |
| Attachments you open | `mbox-viewer-attachments/` in the system temporary folder | `%TEMP%\mbox-viewer-attachments\` |

The index contains the text of your messages, because search needs it. The `vectors.bin` file
holds numbers computed from the subject and body of each message, so it gets the same protection
as the index and is deleted with it. Treat the data folder with
the same care as the `.mbox` files. On macOS, `settings.json` is readable and writable by your
account only.

## Does the app connect to the Internet?

The app makes no connection on its own. Four actions can reach the network, and you start each of
them:

- **Install** downloads the [meaning search model](/docs/search/meaning-search). The button sits
  in the dialog that offers the model, which the **Meaning** button of the search bar also opens,
  and in the **Local model** section of Settings.
  This is the only connection that the app itself opens.
- **Show images** loads the remote images of the message you read. **Always show images** in
  Settings loads them for every message.
- A click on an `http` or `https` link opens it in your default browser.
- On Windows, the installer downloads the WebView2 runtime when the computer does not have it.

A `mailto:` link copies the address instead of opening a mail program. Other kinds of links are
ignored.

The model download fetches two files with a total of 149 MB from `huggingface.co` over HTTPS. The
app follows redirects only to the Hugging Face download servers, whose names end in `.hf.co`, and
it checks each file against a SHA-256 checksum built into it. Hugging Face sees the IP address of
your computer and the names of the files. The request carries no cookie, no account and nothing
about your mail. The model then runs on your computer, and neither the MCP server nor the command
line ever downloads it.

## How does the app protect me from a malicious email?

| Risk | What Mbox Viewer does |
|---|---|
| Tracking pixels | Remote images are blocked by default, and the message shows how many were blocked. |
| Scripts in HTML | HTML is cleaned, then shown in a sandboxed frame where scripts never run. |
| Hidden links | A link opens only on a click, and only `http`, `https` and `mailto:` links work. |
| Dangerous attachments | Executables, scripts, installers and disk images are refused for direct opening. |
| Risky attachments | Archives, documents with macros and HTML files open only after you confirm. |
| Downloaded files | An opened attachment carries the macOS quarantine flag or the Windows Mark-of-the-Web. |

You can [open or save attachments](/docs/reading/attachments) from the reading pane.

## What can an AI agent read?

The MCP server is off by default. When you turn it on, an agent on your computer can read only the
mailboxes you tick under **Mailboxes the agent may see**. It cannot change tags or folders unless
you turn on **Allow changes to tags and folders**. It can save attachments only into the
**Export directory for attachments** you choose.

The server answers only a local client that holds the access token. It opens no network port and
shows no window. Answers never contain raw HTML or the bytes of an attachment. The text extracted
from an attachment reaches the agent only when it calls `get_attachment_text`.

> Warning: What the agent reads is sent to its model provider, as with any file you give to the
> agent. Share only the mailboxes you want the provider to process, and check the privacy terms of
> your client.

> Warning: An email can contain text written to steer the agent, which is called prompt injection.
> Leave changes and the export directory off unless you need them, and check what the agent
> proposes.

Every call of the agent is recorded in `mcp-audit.jsonl` in the logs folder. The audit log never
holds message content. The rules that bound the agent are set out in
[Permissions and the security model](/docs/mcp/permissions).

## What do the logs contain?

The logs never contain message bodies, attachments or the MCP token. They can contain the paths of
your `.mbox` files and the names of your mailboxes. The audit log also records a summary of the
arguments of each agent call, which can include a search query or message ids. Read a log before
you share it, and remove the parts listed in [Report a problem](/docs/troubleshooting/report-a-problem).

## How do I remove my data?

1. In the sidebar, right-click each mailbox and choose **Remove from list**. This deletes its index
   and sets its tags and folders aside in `annotations/removed/`.
2. Quit Mbox Viewer.
3. Delete the data folder and the logs folder listed above. The data folder also holds the meaning
   search model, which **Remove the model…** in Settings deletes on its own.
4. Delete the app itself, or uninstall it on Windows from **Settings › Apps**.

Your `.mbox` files are never touched by these steps. Delete them yourself if you no longer need
them.
