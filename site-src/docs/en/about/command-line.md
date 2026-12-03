---
title: Command line
description: Search, count and export the mailboxes indexed by Mbox Viewer from a terminal, and print JSON. This page documents every flag and exit code.
section: about
order: 5
updated: 2026-12-03
published: 2026-12-02
related:
  - search/operators
  - mcp/tools
  - getting-started/where-your-data-lives
  - getting-started/install-linux
  - search/statistics-and-filters
  - search/meaning-search
faq:
  - q: Does the command line change my mailboxes?
    a: >-
      No. It never indexes a file and never writes the mailbox list, the settings, the tags, the
      folders or the logs, and it leaves your `.mbox`, `.eml` and `.emlx` files untouched. Only
      `--export` writes a file, and it creates that file in the folder you pass with `--out`.
  - q: Why does the command line say that a mailbox is not ready?
    a: >-
      The mailbox has not been indexed yet, or its file changed after indexing. Open the mailbox in
      the Mbox Viewer window, let indexing finish, then run the command again.
  - q: Do I need the MCP token to use the command line?
    a: >-
      No. The command line runs under your own account and reads the data folder of the app
      directly. It needs no token and ignores the MCP settings.
  - q: Which mailboxes can the command line see?
    a: >-
      It sees every mailbox listed in the sidebar of the app, whether or not you shared it with an
      AI agent. Mailboxes you removed from the list are not visible.
  - q: Can I run a command while the app is open?
    a: >-
      Yes. The command line takes no lock on the data folder and opens no window, so it works with
      the app open or closed. A mailbox that the app is indexing at that moment answers with the
      status `indexing`.
  - q: Which query syntax does --search accept?
    a: >-
      It accepts the same query language as the search bar of the app. Operators such as `from:`,
      `has:attachment`, `after:`, `label:` and `tag:` work, and so do `OR`, the minus sign and quotes.
  - q: Can the command line search by meaning?
    a: >-
      Yes, when the meaning search model is installed in the app. Add `--mode hybrid` or
      `--mode semantic` to `--search` or `--search-all`. Without the model, the command stops with
      `model_not_installed` and exit code 1, and it never downloads the model itself.
  - q: How do I use the results in a script?
    a: >-
      Add `--json`. The command then prints one JSON document on standard output, with the same
      shape as the matching MCP tool. Errors go to standard error with a non-zero exit code.
  - q: Do I have to type the full mailbox id?
    a: >-
      No. You can give the mailbox name or the start of it, and case does not matter. When the
      start matches several mailboxes, the command lists them and stops with exit code 2.
  - q: Can I search several mailboxes at once?
    a: >-
      Yes. `--search-all "<query>"` searches every mailbox of the app that is ready and merges the
      results. Each result shows the mailbox it comes from. `--search` still searches one mailbox.
  - q: How do I export messages to a file?
    a: >-
      Run `--export <mailbox>` with `--query`, `--ids` or `--folder`, a `--format` of `mbox` or
      `eml_zip` and an `--out` folder. The command writes one `.mbox` file or one zip of `.eml` files
      into that folder and prints its path.
  - q: Can I export a virtual folder from the command line?
    a: >-
      Yes. Pass `--folder` with the name or the id of the folder to `--export`. A dynamic folder
      exports the messages of its last refresh in the app, because the command line never runs its
      query.
  - q: Where is the executable on my system?
    a: >-
      On macOS it is `/Applications/Mbox Viewer.app/Contents/MacOS/mbox-viewer`. On Windows it is
      `mbox-viewer.exe` in the installation folder, and on Linux it is `/usr/bin/mbox-viewer` or the
      AppImage file.
---

Mbox Viewer has a command line that lists, searches and reads the mailboxes you indexed in the
app. It prints readable text by default and one JSON document with `--json`, which makes it usable
from shell scripts and other programs. It reads the indexes that the app built, so open and index
each mailbox in the app before you query it here. Version 0.5.1 added it. Version 0.6.0 added
statistics, similar messages, attachment text, export and a search over every mailbox. With
version 0.7.0 or later, `--export` also takes a virtual folder, and `--tags-and-folders` shows
whether each folder is static or dynamic. Every command only reads, except `--export`, which writes one new file into the folder you name.

## Where is the executable?

The command line is the app executable started with a command flag. It opens no window.

| System | Executable |
|---|---|
| macOS | `/Applications/Mbox Viewer.app/Contents/MacOS/mbox-viewer` |
| Windows | `%LOCALAPPDATA%\Mbox Viewer\mbox-viewer.exe` in a default installation |
| Linux, `.deb` package | `/usr/bin/mbox-viewer` |
| Linux, AppImage | The `.AppImage` file itself, for example `~/Applications/mbox-viewer.AppImage` |

The examples on this page write `mbox-viewer`. On macOS, an alias saves typing:

```sh
alias mbox-viewer='/Applications/Mbox\ Viewer.app/Contents/MacOS/mbox-viewer'
```

> Note: On Windows, the executable is a windowed program. An interactive `cmd.exe` prompt does not
> wait for it and does not set `%ERRORLEVEL%` to its exit code, so the prompt can come back before
> the output. PowerShell waits only when you pipe or redirect the output. A batch file, Git Bash and
> other POSIX shells wait on their own. The next section gives the forms that wait in `cmd.exe` and
> PowerShell.

## How do I run it from cmd.exe or PowerShell?

In `cmd.exe`, run the executable through `start "" /wait`. The empty `""` is the window title that
`start` expects before a quoted path, and `/wait` makes the prompt wait for the exit code:

```bat
start "" /wait "%LOCALAPPDATA%\Mbox Viewer\mbox-viewer.exe" --list-mailboxes --json > out.json
echo %ERRORLEVEL%
```

In PowerShell, `Start-Process` waits, writes the output to a file and returns the exit code:

```powershell
$exe = "$env:LOCALAPPDATA\Mbox Viewer\mbox-viewer.exe"
$p = Start-Process -FilePath $exe -ArgumentList '--list-mailboxes','--json' -NoNewWindow -Wait -PassThru -RedirectStandardOutput out.json
$p.ExitCode
```

An argument that holds a space needs its own double quotes inside the single quotes. For example,
write `'"All mail"'` for the mailbox `All mail`. You can also pipe the output into `Out-String`, as
`& $exe --list-mailboxes | Out-String` does. PowerShell then waits and sets `$LASTEXITCODE`. Windows PowerShell 5.1 decodes a pipe or a `>` redirection
with the console code page, which garbles accented letters. Run
`[Console]::OutputEncoding = [System.Text.Encoding]::UTF8` first to avoid that.
`-RedirectStandardOutput` writes the bytes unchanged.

## Which commands are there?

The first argument chooses the command. Its arguments and options follow in any order.

| Command | Arguments | What it prints |
|---|---|---|
| `--list-mailboxes` | (none) | Every mailbox of the app with its id, kind, status, message count, date range and path |
| `--search` | `<mailbox>`, then an optional query | One page of matching messages with their ids |
| `--message` | `<mailbox> <id>` | The headers, the attachment list and the text of one message |
| `--thread` | `<mailbox> <id>` | The messages of the thread that contains that message, in date order |
| `--labels` | `<mailbox>` | The Gmail labels of the mailbox with their message counts |
| `--tags-and-folders` | `<mailbox>` | The tags and virtual folders of the mailbox with their counts, and the kind of each folder |
| `--search-all` | An optional query | One page of matching messages from every mailbox, with the mailbox of each |
| `--stats` | `<mailbox>`, then an optional query | Message counts grouped by the dimension that `--group-by` names |
| `--similar` | `<mailbox> <id>` | The messages closest to that message |
| `--attachment-text` | `<mailbox> <id> <index>` | The text extracted from one attachment of the message |
| `--export` | `<mailbox>` | The path of the `.mbox` or `.zip` file written with the chosen messages |
| `--help` | (none) | The usage of every command and option |
| `--version` | (none) | The version, as in `mbox-viewer {{version}}` |

A first argument that does not start with `--` opens the app as usual, so `mbox-viewer Inbox.mbox`
still opens a file in the window. Any other first argument that starts with `--` is a usage error,
so a typo never opens a window.

## Which options are there?

| Option | Values | Used by | Effect |
|---|---|---|---|
| `--limit N` | 1 to 1000 | `--search`, `--search-all` | It sets the number of results on the page. The default is 50. |
| `--limit N` | 1 to 100 | `--stats` | It sets the number of groups printed. The default is 20. |
| `--limit N` | 1 to 50 | `--similar` | It sets the number of messages printed. The default is 10. |
| `--offset N` | 0 to 10000 | `--search`, `--search-all` | It skips that many results to show the next page. The default is 0. |
| `--sort ORDER` | `date_desc`, `date_asc` or `relevance` | `--search`, `--search-all` | It orders the results. The default is `date_desc`. It puts the newest message first. |
| `--mode MODE` | `keyword`, `semantic` or `hybrid` | `--search`, `--search-all` | It chooses how the query is matched. The default is `keyword`. The other modes need the meaning search model. |
| `--max-chars N` | 1000 to 20000 | `--message` | It cuts the text of the message at N characters. The default is 20000. |
| `--max-chars N` | 1000 to 200000 | `--attachment-text` | It cuts the text of the attachment at N characters. The default is 20000. |
| `--group-by DIM` | `sender`, `domain`, `month`, `label` or `weekday` | `--stats` | It chooses how the messages are counted. It is required. |
| `--query Q` | A query | `--export` | It exports every message that matches the query. An empty query selects every message. |
| `--ids LIST` | Message ids separated by commas | `--export` | It exports these messages. |
| `--folder F` | The name or the id of a virtual folder | `--export` | It exports every message of that folder. Give exactly one of `--query`, `--ids` and `--folder`. |
| `--format F` | `mbox` or `eml_zip` | `--export` | It writes one `.mbox` file or one zip of `.eml` files. The default is `mbox`. |
| `--out DIR` | An existing folder | `--export` | It names the folder that receives the file. It is required. |
| `--file-name NAME` | A plain file name | `--export` | It names the file. The default is `<mailbox name> export.mbox` or `<mailbox name> export.zip`. |
| `--overwrite` | (none) | `--export` | It replaces a file of the same name. Without it, an existing file stops the command. |
| `--json` | (none) | Every data command | It prints one JSON document instead of the text. |
| `--` | (none) | Every command | It ends the options, so that a query word can start with `--`. |

An option with a value accepts both `--limit 20` and `--limit=20`. A number outside its range is
refused instead of being rounded to the nearest limit. An option given twice, an option of another
command, a missing argument and an extra argument also stop the command with exit code 2.

## How do I name a mailbox?

Every command except `--list-mailboxes`, `--help` and `--version` takes a `<mailbox>` argument.
Mbox Viewer looks for it in this order, and case does not matter for names:

1. It takes the mailbox whose 16-character id is exactly the argument.
2. It takes the only mailbox whose name equals the argument.
3. It takes the only mailbox whose name starts with the argument.

The name is the one shown in the sidebar. For instance, the file `All mail.mbox` appears as
`All mail`. Accented letters match whether the file name stores them as one character or as a
letter followed by an accent, as macOS archives often do. When the start of a name matches several mailboxes, the command prints each candidate
with its id, kind and path. It then exits with code 2. Pass the id or a longer start of the name.

## How do I list my mailboxes?

```sh
mbox-viewer --list-mailboxes
```

```text
ID                NAME               KIND    STATUS  MESSAGES  FIRST       LAST        PATH
3f9a1c0d5b7e2a64  All mail           mbox    ready      48213  2009-04-02  2024-11-28  /home/alex/Mail/All mail.mbox
a07c6e19d2f4b851  Thunderbird Inbox  mbox    stale       9120                          /home/alex/Mail/Inbox.mbox
5d2e8b3f0a9c6714  invoices           folder  ready        312  2021-01-04  2024-10-30  /home/alex/Mail/invoices
```

`KIND` is `mbox`, `eml`, `emlx` or `folder`. The status tells you whether a mailbox can be read:

| Status | Meaning |
|---|---|
| `ready` | The index matches the file, so every command works on the mailbox. |
| `indexing` | The app is indexing the mailbox right now. |
| `stale` | The file changed since indexing, or the index format is outdated. Reindex it in the app. |
| `missing` | The file or folder is no longer at its path. |
| `error` | The index cannot be read. Reindex the mailbox in the app. |

With `--json`, the command prints the result of the `list_mailboxes` MCP tool for every mailbox.
Empty fields are left out, so `date_min`, `date_max` and `labels` appear only when the mailbox has
them:

```json
{
  "mailboxes": [
    {
      "id": "3f9a1c0d5b7e2a64",
      "name": "All mail",
      "path": "/home/alex/Mail/All mail.mbox",
      "kind": "mbox",
      "status": "ready",
      "message_count": 48213,
      "date_min": "2009-04-02T10:15:00+02:00",
      "date_max": "2024-11-28T18:40:12+01:00",
      "labels": [{ "name": "Inbox", "count": 20114 }]
    }
  ]
}
```

When the app has no mailbox yet, the text output says so and the JSON output holds an empty
`mailboxes` list. Both exit with code 0.

## How do I search a mailbox?

Give the mailbox first, then the query:

```sh
mbox-viewer --search "All mail" 'from:olivia has:attachment after:2024/01/01' --limit 3
```

```text
     ID  DATE              FROM                                SUBJECT
1834217  2024-03-14 09:12  Olivia Martin <olivia@example.com>  Mockups for the Atlas launch
1790544  2024-02-27 16:48  Olivia Martin <olivia@example.com>  Re: Brand guide, second draft
1722091  2024-01-09 11:03  Olivia Martin <olivia@example.com>  Signed contract
Messages 1 to 3 of 14. Use --offset 3 for the next page.
```

Quote the query, because the shell treats `(`, `)`, `$` and `!` as special characters. Single
quotes keep them intact in bash and zsh. In PowerShell and `cmd.exe`, use double quotes. Several
query words without quotes are joined with spaces, and no query at all lists every message. A query
can hold up to 2000 characters, the same limit as the MCP tool. The ID column holds the message id
that `--message` and `--thread` accept.

With `--json`, the command prints the result of the `search_messages` MCP tool:

```json
{
  "total": 14,
  "offset": 0,
  "limit": 3,
  "next_offset": 3,
  "items": [
    {
      "id": 1834217,
      "date": "2024-03-14T09:12:40+01:00",
      "from": ["Olivia Martin <olivia@example.com>"],
      "to": ["Alex Moreau <alex@example.com>"],
      "subject": "Mockups for the Atlas launch",
      "snippet": "Here are the three mockups we discussed on Tuesday",
      "has_attachment": true,
      "labels": ["Projects/Atlas"],
      "tags": ["Client Atlas"]
    }
  ]
}
```

`next_offset` is `null` on the last page. `snippet` holds plain text of up to 200 characters, and
empty lists such as `folders` are left out. A query that matches nothing prints
`No message matches the query.` and exits with code 0, and with `--json` the `total` is 0. When the
query has a problem that the app would show as a warning, such as an unknown operator, the warning
goes to standard error as `mbox-viewer: warning: <code>: <message>`. This also happens with
`--json`, and the JSON document then carries the same warnings in its `warnings` list.

## How do I read a message or a thread?

```sh
mbox-viewer --message "All mail" 1834217
```

```text
Id: 1834217
Date: 2024-03-14T09:12:40+01:00
From: Olivia Martin <olivia@example.com>
To: Alex Moreau <alex@example.com>
Subject: Mockups for the Atlas launch
Message-ID: a1b2c3@example.com
Labels: Projects/Atlas
Tags: Client Atlas
Attachments:
  0. atlas-mockups.pdf (application/pdf, 2.4 MB)

Here are the three mockups we discussed on Tuesday.
```

The text comes from the plain text part of the message, or from its HTML part converted to text.
The command never prints HTML, raw headers or the content of an attachment. `--max-chars` cuts a
long text, and a line at the end says so. With `--json`, the command prints the result of the
`get_message` MCP tool.

`--thread "All mail" 1834217` prints the thread of that message, one block per message in date
order. It shows at most 50 messages around the one you named, and each text is cut at 2000
characters. When the thread is longer, the first line says how many messages it shows. Run
`--thread` again with the first or last id shown to see the earlier or later messages. Use
`--message` to read one of them in full. With `--json`, the command prints the
result of the `get_thread` MCP tool.

## How do I list labels, tags and folders?

```sh
mbox-viewer --labels "All mail"
mbox-viewer --tags-and-folders "All mail"
```

```text
KIND     NAME          COUNT  DETAIL
tag      Client Atlas     12  color blue
folder   Invoices         48  query subject:invoice
dynamic  Unpaid            9  query folder:Invoices -tag:paid
```

`--labels` prints one line per Gmail label with its message count. It lists every label of the
mailbox, while the MCP tool stops at 100 labels. `--tags-and-folders`
lists the tags first and the virtual folders after them. The `KIND` column says `folder` for a static folder
and `dynamic` for a dynamic folder, and `DETAIL` gives the saved query. The count of a dynamic folder is the one of its last refresh
in the app. When the
file that holds the tags and folders cannot be read, the command stops with exit code 1. Open the
mailbox in the app to repair the file. With `--json`, they
print the results of the `list_labels` and `list_tags_and_folders` MCP tools. The
[Tools reference](/docs/mcp/tools) describes every JSON field of these results.

## How do I search every mailbox at once?

```sh
mbox-viewer --search-all 'subject:"annual report"'
```

`--search-all` runs the query on every mailbox of the app that is `ready`. It merges the results and
puts the newest first. Each line shows the mailbox the message comes from. Pass that mailbox and the id to
`--message` to read the message. With `--json`, the command prints the result of the
`search_all_mailboxes` MCP tool, where each item carries its `mailbox` id. Unlike the MCP tool,
the command line searches every mailbox of the sidebar, shared with agents or not.

## How do I search by meaning?

```sh
mbox-viewer --search "All mail" 'from:olivia contract renewal' --mode hybrid
mbox-viewer --search-all 'facture impayée' --mode semantic --sort relevance
```

`--mode` works with `--search` and `--search-all`, and it needs the
[meaning search model](/docs/search/meaning-search) installed in the app. The command line never
downloads the model and never prepares a mailbox. It loads the installed model, computes the vector
of the query and reads the data that the app prepared.

| Mode | What the command prints |
|---|---|
| `keyword` | The command prints the messages that contain the words of the query. This is the default. |
| `semantic` | The command prints the messages whose topic is closest to the plain words of the query. `--sort relevance` orders them by closeness. |
| `hybrid` | The command merges the keyword results and the semantic results, like the **Meaning** button of the app. |

Operators such as `from:` and `after:`, and words with a minus sign, filter the results in every
mode. With `--json`, an item found only by meaning carries `semantic_match: true`. While a mailbox
is still being prepared, the command writes the warning `semantic_index_incomplete` to standard
error. Without the model, `semantic` and `hybrid` stop with this error and exit code 1:

```text
mbox-viewer: model_not_installed: The meaning search model is not installed: install it in Settings
```

## How do I count messages?

```sh
mbox-viewer --stats "All mail" 'after:2024/01/01' --group-by sender
```

`--stats` counts the messages that match the query and groups them by sender, domain, month, label
or weekday. The largest groups come first. Months and weekdays come in calendar order instead.
Months are written `YYYY-MM` and weekdays go from `1` for Monday to `7` for Sunday. Both are
counted in the time zone of the computer, like `after:` and `before:`. The output prints one line per group with its count, and the number of matching
messages.
With `--json`, the command prints the result of the `get_statistics` MCP tool.
[Statistics and filters](/docs/search/statistics-and-filters) explains the counts.

## How do I find similar messages?

```sh
mbox-viewer --similar "All mail" 1834217
```

The command prints the messages closest to message 1834217 and puts the closest first. It leaves
out the message itself, the other messages of its conversation and every copy with the same
Message-ID. When the meaning search model is installed and the message is prepared, the command
also takes the topic of the message into account. With `--json`, it prints the result of the
`search_similar` MCP tool.
[Similar messages](/docs/reading/similar-messages) explains how the app compares messages.

## How do I read the text of an attachment?

```sh
mbox-viewer --attachment-text "All mail" 1834217 0
```

The last argument is the number of the attachment in the list that `--message` prints. The first
attachment is number 0. The command extracts the text of that attachment with the same reader
that the app uses to index it. A format the app does not read, a scanned page, or a PDF, Office or
OpenDocument file over 20 MiB has no text, and the command says so. A text file over 20 MiB is read
up to 20 MiB. With `--json`, it prints the result of the `get_attachment_text` MCP tool.
[Search inside attachments](/docs/search/attachments-content) lists the formats.

## How do I export messages?

```sh
mbox-viewer --export "All mail" --query 'label:Projects/Atlas' --format mbox --out ~/Exports
mbox-viewer --export "All mail" --ids 1834217,1790544 --format eml_zip --out ~/Exports
mbox-viewer --export "All mail" --folder Invoices --out ~/Exports
```

`--export` writes the chosen messages into the folder named by `--out` and prints the path of the
file. The `mbox` format writes one `.mbox` file that holds the original bytes of each message, with
a `From ` line before each one (the mboxrd variant). The `eml_zip` format writes one zip file with
one `.eml` file per message, named after the message id and its subject. Any mail client that
reads mbox or `.eml` files can open the result.

- `--folder` accepts the name or the id of a folder, and case does not matter in the name. A
  dynamic folder exports the messages of its last refresh in the app. When that refresh may be out
  of date, the command prints a warning on stderr with its date.
- One command exports 10,000 messages and 2 GiB of messages at most.
- The file appears under its final name only once it is complete.
- The command never changes the source mailbox, its tags or its folders. Even with `--overwrite`,
  it refuses an export file that is the file of a mailbox. It also refuses an `--out` folder that
  lies inside a folder of messages opened as a mailbox.

## Which exit codes does it return?

| Code | Meaning | Example |
|---|---|---|
| 0 | The command succeeded, even when a search found nothing. | `--search` with no match, or a reader such as `head` that stops early |
| 1 | The mailbox, the message, the folder or the attachment was not found, the mailbox cannot be read, or there is nothing to export. | An unknown mailbox, a mailbox that is not `ready`, a `--mode` other than `keyword` without the meaning search model, an unknown message id, an unknown attachment index, an unknown or empty `--folder`, an unreadable tags file, an export query that matches nothing, or an export file that would replace or go into the mail of a mailbox |
| 2 | The command line is wrong, or the export is too large. | An unknown flag, a missing argument, a number out of range, a name that matches several mailboxes, a bad `--out` or `--file-name`, or more than 10,000 messages or 2 GiB to export |
| 3 | The data folder of the app cannot be read. | An unreadable data folder or a corrupt `mailboxes.json` |
| 4 | The output cannot be written. | A full disk while standard output goes to a file, or an export file that exists without `--overwrite` |

Every error writes its text to standard error after `mbox-viewer:` and leaves standard output
empty. This holds with `--json` too, so a script can test the exit code and parse standard output
only on success. That works in a POSIX shell, in a batch file and with the Windows forms shown
earlier on this page:

```sh
if mbox-viewer --search invoices 'label:paid' --json > paid.json; then
  echo "saved"
else
  echo "search failed with code $?" >&2
fi
```

These are the main error texts:

| Text after `mbox-viewer:` | Exit code |
|---|---|
| `mailbox not found: <argument>` | 1 |
| `mailbox_not_ready: mailbox "<name>" is not ready (<status>)` | 1 |
| `message not found: <id>` | 1 |
| `model_not_installed: The meaning search model is not installed: install it in Settings` | 1 |
| `the tags and folders of mailbox "<name>" cannot be read.` | 1 |
| `"<argument>" matches several mailboxes:` followed by the candidates | 2 |
| `unknown command <flag>` or `unknown option <flag>` | 2 |

## What does the command line not do?

- It never indexes or reindexes a file. Open the mailbox in the app for that.
- It never downloads the meaning search model and never prepares a mailbox for meaning search.
  Install the model in the app.
- It never changes tags, virtual folders, settings or the mailbox list.
- It writes no file, except the one `--export` creates in the folder you name.
- It reads the data folder of the installed app only, the one described in
  [Where your data lives](/docs/getting-started/where-your-data-lives).

The command line answers the person at the keyboard. It uses neither the MCP token nor the list of
mailboxes shared with agents, and it writes nothing to the MCP audit log. For an AI agent, use
[the MCP server](/docs/mcp/overview), which applies those permissions and logs every request.
