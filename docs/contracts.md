# Interface contracts

**Source of truth = the skeleton code** (public signatures, contract doc comments):

| Layer | File | Role |
|---|---|---|
| Errors | `src-tauri/src/error.rs`, `messages.rs` | `AppError` → `{kind, message, code, params}`; codes and English templates |
| mbox | `src-tauri/src/mbox/splitter.rs`, `message.rs` | `MboxSplitter`, `RawMessage`, `ParsedMessage`, `parse_message`, `attachment_bytes`, `attachments_bytes` (several attachments in a single parse) |
| Query | `src-tauri/src/query/mod.rs` | `parse`, `parse_with`, AST `Node`/`Term`/`TextField`, `Query` |
| Index | `src-tauri/src/index/mod.rs`, `indexer.rs` | `MailboxIndex`, `IndexWriterHandle`, `SearchOptions`, `MessageSummary`, `SearchResponse`, `index_mailbox`, `IndexingProgress` |
| State | `src-tauri/src/state.rs` | `AppState`, `MailboxInfo`, `MailboxMeta`, `MailboxStatus` |
| Commands | `src-tauri/src/commands/mod.rs` | Tauri commands + `MessageDetail` |
| Front | `src/api/types.ts`, `src/api/index.ts` | TS mirror of the DTOs + `Api` interface |

The `todo!()` bodies are to be replaced; **signatures, serde field names and documented semantics
do not change** without a coordinated update of both sides (Rust + TS).

User-facing backend strings (errors, `status_message`, search warnings) are English and listed
in `docs/messages.md`, which is authoritative for their exact wording.

## Tauri commands (Rust name → camelCase JS parameters)

| Command | Parameters | Returns | Notes |
|---|---|---|---|
| `open_mailbox` | `path` | `MailboxInfo` | Registers the mailbox, starts indexing if the index is missing or outdated; returns immediately (status `indexing` or `ready`). Opening the same path twice = same `id`, no double indexing. |
| `list_mailboxes` | (none) | `MailboxInfo[]` | Restores `mailboxes.json` at startup; missing files → `missing`, modified files → `stale`. The reason for a `stale` status is in `status_reason` (English text in `status_message`, `MSG_*` constants of `state.rs`, see `docs/messages.md`; `src/lib/mailbox.ts` reads the reason only): `modified` (reindexing on the user's initiative), `old_format` and `incomplete` (file unchanged: the frontend starts `reindex_mailbox` as soon as the mailbox is opened), `unreadable_index`. The frontend calls it **after** attaching its listeners: the first call releases the `open-files` received before (argv, second instance, Finder open at launch). |
| `remove_mailbox` | `mailboxId` | (none) | Cancels the running indexing, deletes the index and the persisted entry. The annotations file is set aside (see "Persistence"), not deleted. |
| `reindex_mailbox` | `mailboxId` | `MailboxInfo` | Rebuilds the index (in a separate directory). File unchanged: the mailbox stays `ready` and browsable with `progress` filled in until the swap; during the final swap (a few ms), commands that read the index or the annotations wait for the new index instead of failing; cancellation/failure → the old index is kept. Otherwise status `indexing`. |
| `cancel_indexing` | `mailboxId` | (none) | Idempotent. |
| `search` | `mailboxId, query, offset, limit, sort?` | `SearchResponse` | Empty `query` → all messages; `limit` capped at 200; `sort` defaults to `date_desc`. |
| `get_message` | `mailboxId, id` | `MessageDetail` | Rereads the message from the mbox file (at most its first 64 MiB). `text_body` / `html_body` cut at 8 MiB, ended by the marker `[… content truncated …]` (text: after an empty line; HTML: final `<p>` paragraph, with no partial tag). Message larger than 64 MiB: `truncated: true` (the UI shows it); `attachments` (and `summary.attachment_*`) read from the whole message if it is at most 256 MiB (`state::MAX_ATTACHMENT_SCAN_BYTES`), otherwise from its first 64 MiB. |
| `get_raw_message` | `mailboxId, id` | `string` | Lossy UTF-8. |
| `save_attachment` | `mailboxId, id, attachmentIndex` | `string \| null` | Native "Save As" dialog opened on the Rust side (Downloads folder, sanitized name); `null` if cancelled, otherwise the written path. File marked as "downloaded" (macOS quarantine / Windows Mark-of-the-Web). See v0.2 below. |
| `open_attachment` | `mailboxId, id, attachmentIndex` | (none) | Temporary file marked as "downloaded" + `tauri_plugin_opener::open_path`. Executables / disk images refused (error); archives, macro-enabled documents, HTML/SVG: native confirmation dialog (declined → resolves without error, nothing is opened). |
| `suggest_senders` | `mailboxId, prefix` | `Suggestion[]` | ≤ 10 results. |
| `get_settings` | (none) | `Settings` | See "i18n layer (v0.3)". |
| `set_settings` | `settings` | `Settings` | Persists, rebuilds the native menu; write failure → `io` error, previous settings kept. See "i18n layer (v0.3)". |

Error: the `invoke` promise is rejected with `AppError` (`{kind, message, code, params}`, see
"Structured errors" below).

## Backend → frontend events

| Name | Payload | When |
|---|---|---|
| `indexing-progress` | `IndexingProgress` | ≤ 10×/s during indexing, then the final phase. Phase `queued`: at most 2 concurrent indexing jobs (`state::MAX_CONCURRENT_INDEXING`), the next ones wait and start in arrival order (cancellable through `cancel_indexing` / `remove_mailbox`); the UI shows "Queued". |
| `mailbox-updated` | `MailboxInfo` | status change (ready/error/cancelled/removed…), including a modified (`stale`) or vanished (`missing`) file detected while rereading a message |
| `open-settings` | (none, `null`) | "Preferences…" / "Settings…" item of the native menu (see "i18n layer (v0.3)") |
| `open-files` | `string[]` | File › Open menu (after the native dialog on the Rust side), `.mbox` association (macOS `RunEvent::Opened`, Windows argv at launch or from a second instance, single-instance plugin), deferred until the first `list_mailboxes` |

Drag and drop uses the native webview event (`onDragDropEvent`), not a custom event.

## Invariants

- `MessageSummary.id` is the stable identifier of a message within a mailbox: its position in the file
  (0-based, file order). **Ids are not necessarily contiguous**: messages deleted by Thunderbird but still
  present in a non-compacted folder (`X-Mozilla-Status` with bit `0x0008`) are not indexed and leave a gap;
  `message_count` counts the indexed messages.
- A message larger than 64 MiB is indexed on its first 64 MiB (headers + start of the body), with its real
  size, and counted in `error_count` ("truncated message" in the log).
- Dates: Unix seconds UTC everywhere; the UI formats them in local time.
- `snippet` and `preview`: HTML-escaped plain text; only `<b>` is allowed in `snippet`.
- `html_body` is raw: **the frontend must** sanitize it (DOMPurify) and render it in an
  `<iframe sandbox>` without `allow-scripts`, remote images blocked by default.
- Links in the HTML body: opened outside the application (http, https, mailto only), never
  inside the iframe. The frontend intercepts the click when the engine runs its listeners inside
  the iframe (WebView2/Chromium) and calls `openUrl` (opener plugin). WebKit (WKWebView) does not
  run them in a script-less iframe: the link (`target=_blank`, iframe `allow-popups`) emits a
  new-window request handled by the **backend** (`on_new_window` of the main window: URL filtered
  on these schemes → opener, then the window is denied).
- Gmail labels are indexed as is (case preserved in `labels`/facets; folded comparison in search).
  A label is a whole value (never split on commas); `label:a-b` also matches `A/B`, `A b`, `A: b`…
  (slug form). `is:`/`in:` cover the English **and French** names of the system labels
  (`in:sent` = `Sent` | `Envoyés` | `Messages envoyés`, etc.): tables `SENT`, `UNREAD`… of
  `src-tauri/src/query/parser.rs`, mirrored by `SYSTEM` in `src/lib/labels.ts`.
- `Attachment.is_inline` (Rust and TS) = an `image/*` image whose `Content-ID` is referenced by
  `cid:` in the body HTML (shown in the body). A `Content-Disposition: inline` part that is not
  referenced, or is not an image, is a real attachment (`is_inline = false`): listed in the UI and
  counted by `has:attachment` / `filename:`. Indexes created before this change must be rebuilt.

## Annotations layer (v0.2): virtual folders, tags, reading comfort

Spec: `docs/superpowers/specs/2026-12-01-annotations-design.md`. Implementation: `src-tauri/src/annotations.rs`
(DTOs `TagInfo`, `FolderInfo`, `AnnotationsView`, constants, `message_key`, `AnnotationStore`), `AppState`
methods (`src-tauri/src/state.rs`) called by the commands of `src-tauri/src/commands/mod.rs`, TS mirror
in `src/api/types.ts` + `src/api/index.ts` (`Api` interface). The mock (`src/api/mockAnnotations.ts`) reproduces
the same rules, error messages, warnings and sort orders.

### Commands (all return the up-to-date `AnnotationsView`; `AppError` errors)

The error messages below (English, exact wording in `docs/messages.md`) carry a stable `code` and `params`
("i18n layer (v0.3)" below); the UI translates them by code (`src/lib/errors.ts::errorMessage`, keys
`error.<code>` of `src/i18n.ts`) and never matches the English text.

| Command | JS parameters | Rules |
|---|---|---|
| `get_annotations` | `mailboxId` | unknown mailbox → `mailbox_not_found` (all commands) |
| `create_tag` | `mailboxId, name, color` | trimmed name, non-empty, ≤ 60 chars, with no control character or quotation mark (`"` `“` `”` `«` `»` `„`: the name must be writable as `tag:"…"`), unique (case-insensitive), otherwise an `other` error (`The name cannot be empty`, `The name cannot exceed 60 characters`, `The name cannot contain control characters`, `The name cannot contain quotation marks`, `A tag named "X" already exists`); `color` ∈ 0..15, otherwise `Invalid color: N (expected 0 to 15)`. Check order: name, color, uniqueness |
| `update_tag` | `mailboxId, tagId, name?: string\|null, color?: number\|null` | `null` fields = unchanged; unknown id → `other` `Tag not found: <id>`. Rename: the `tag:<old name>` terms of the folders' stored queries (`FolderInfo.query`) become `tag:"<new name>"` (`query::rename_annotation_term`), in the same write |
| `delete_tag` | `mailboxId, tagId` | removes the tag from every message |
| `create_folder` | `mailboxId, name, query?: string\|null` | same name rules (`A folder named "X" already exists`); `query` trimmed, empty → `null` |
| `rename_folder` | `mailboxId, folderId, name` | unknown id → `other` `Folder not found: <id>`. The `folder:<old name>` terms of the folders' stored queries are rewritten (like `update_tag`) |
| `delete_folder` | `mailboxId, folderId` | removes the folder from every message |
| `set_message_tags` | `mailboxId, ids: number[], add: string[], remove: string[]` | `add` then `remove`; unknown ids ignored; unknown tag → `other` error `Tag not found: <id>`, nothing is changed |
| `add_to_folder` / `remove_from_folder` | `mailboxId, folderId, ids: number[]` | idempotent |
| `add_search_to_folder` | `mailboxId, folderId, query` | runs the query (`tag:`/`folder:` included) for all ids; > 500,000 (`annotations::FOLDER_ADD_CAP`) → `other` error `Too many results ({n}) for a folder (max {cap})` (numbers with digit grouping) without adding anything. `add_to_folder` has no cap |
| `save_attachment` (**changed**) | `mailboxId, id, attachmentIndex` → `string \| null` | the native "Save As" dialog is opened on the Rust side (`tauri_plugin_dialog`, Downloads folder, sanitized name); `null` if cancelled; the written path otherwise. `destPath` is removed from the contract (defence in depth, SEC-10). |

### Search

- Operators `tag:"Name"` and `folder:"Name"` (value = word or phrase; case-insensitive). AST: `Node::Tag(String)`,
  `Node::Folder(String)` produced by `query::parse`; the state layer resolves them into `Node::IdSet(Vec<u64>)`
  (unknown name → `IdSet(vec![])` + warning `Unknown tag: "Name"` / `Unknown folder: "Name"`, once per name)
  before `MailboxIndex::search`; the index turns `IdSet` into a `TermSetQuery` on the `id` field. `-tag:x` =
  messages without this tag (all messages if the tag is unknown). Empty value → warning, operator ignored.
  `highlight_terms` does not include tag/folder names.
- `MessageSummary.tag_ids` / `folder_ids`: filled by the state layer on every result of `search` and
  `get_message` (summary + thread), in tag / folder creation order. Empty on the index side.
- `AnnotationsView.tags` / `folders`: sorted by lowercased name (code point order), then by id; the UI
  re-sorts them according to the language (`Intl.Collator`). `count` = number of messages (ids) in the current
  index; Message-ID duplicates share their annotations and are each counted.
- Key ↔ `id` resolution: tantivy field `message_key` (STRING | FAST) holding the `annotations::message_key`
  of each message (`message_id`, already indexed as is as STRING but case-sensitive, is unchanged).
  Any change to the schema or to the indexed content increments `index::schema::INDEX_FORMAT_VERSION` (= 4), stored in
  `mailbox-meta.json` (`index_format`, missing = 0) and compared on reopening (≠ → `stale` `Index format
  outdated`, reindexing); `app_version` stays informative.

### Persistence

`app_local_data_dir/annotations/<mailbox_id>.json`, atomic write, compact JSON, `version: 1`, keys
`mid:<message-id in ASCII lowercase>` or `h:<32 hex>` (`annotations::message_key`; Message-ID missing or longer than
998 bytes → `annotations::content_key`, BLAKE3 hash of the raw `Date` header, the subject, `From`/`To`/`Cc`,
the text and HTML bodies without `\r` and the names/types/sizes of the attachments: independent of the message
position and of the status headers rewritten by mail clients; two messages with identical content share their
annotations, like duplicated Message-IDs). The `seq:<id>` position keys of v0.2.0 are migrated on first
resolution to the `h:` key of the message at that position if the indexed mbox file has not been modified since
the last write of the annotations; otherwise (or empty position / position held by a message with a Message-ID)
they become `orphan:seq:<id>`, kept but never resolved.
The file is only created on the first change; a key with no annotation left is removed from it; an assignment
with no effect writes nothing.
File unreadable for another reason (permissions…): changes are refused so as not to overwrite it. Corrupt file →
renamed `.bak-<timestamp>`, empty store, warning logged. `remove_mailbox` moves the file to
`annotations/removed/<mailbox_id>.<size>.<mtime>.json` (signature of the mbox file at removal). `open_mailbox` of a
never-registered path with no annotations takes over those of a moved or renamed file, recognised by its signature
(size + modification date): copy of the file of a `missing` mailbox with the same signature, otherwise the most
recent `removed/` backup with the same signature (moved).
After (re)indexing (`ready`), keys are resolved into ids; a key that cannot be found is kept in the file but
ignored (count excludes the unresolved ones).
Mailbox without an index (`missing`, `stale`, first indexing): tag/folder CRUD possible, `count` = number of
annotated keys; assignments (`set_message_tags`, `*_folder`) require a ready mailbox (`index` error otherwise).

### Events and links

- `main` window: `"create": false` in `tauri.conf.json`; created in `setup` (`lib.rs::create_main_window`,
  `WebviewWindowBuilder::from_config`, after `app.manage(AppState)`) to attach the `on_new_window` handler
  (`links::classify_new_window`). Every window option is still declared in `tauri.conf.json`.
- `mailto-requested` `{ address }`: emitted by the backend when the webview requests a new window to
  `mailto:` (click inside the sandboxed iframe under WebKit/macOS); the UI copies the address and shows a toast.
- New window to `http(s)`: opened by the backend through `tauri_plugin_opener::open_url`, then denied
  (`NewWindowResponse::Deny`). The application origin (`tauri://localhost`, `tauri.localhost`, `ipc.localhost`,
  `asset.localhost`, dev server in debug) and any other scheme are silently denied (`debug` log).
  `mailto:` address: part before `?`, `%XX` decoded, with no control character (Cc), invisible formatting
  (Cf: bidi, zero width, BOM) or U+2028/U+2029, ≤ 2,048 bytes.
  The frontend applies the same rule (stricter: controls `\p{Cc}`, formats `\p{Cf}`, U+2028/U+2029)
  to every copied address (`lib/annotations.ts::cleanAddress`, called by `copyAddress`), including
  a `mailto:` intercepted in the iframe (WebView2) or received through `mailto-requested`.
- `Api.copyText`: `clipboard-manager` plugin (`clipboard-manager:allow-write-text`); mock → `navigator.clipboard`.
- Webview permissions (`src-tauri/capabilities/default.json`, least privilege): `dialog:allow-open`,
  `opener:allow-open-url` restricted to `http://*` / `https://*`, `clipboard-manager:allow-write-text`, `core:default`,
  `core:window:allow-set-title`, `log:default`. The "Save As" and confirmation dialogs are opened
  on the Rust side, attached to the calling window (modal).
- `Api.openExternal`: `http`/`https` only on the front side (toast otherwise).

## i18n layer (v0.3): language setting and structured codes

The interface stays bilingual (English, French) through `src/i18n.ts`, and the user picks the
language in the app. Backend strings keep their English text (logs, fallback) but every
user-facing error, search warning and mailbox status reason also carries a stable code that the
UI translates. Codes are listed in `docs/messages.md`.

### Settings

- `Settings { language: "system" | "en" | "fr" }` (Rust `settings::Settings`, TS `Settings`),
  persisted in `app_local_data_dir/settings.json` (atomic write, missing file = defaults,
  corrupt file = defaults and a warning in the log), loaded into `AppState` at startup.
- Commands: `get_settings()` → `Settings`; `set_settings(settings)` → `Settings` (persists, rebuilds
  the native menu in the new language immediately, drives the language of native dialogs).
- Event `open-settings` (no payload): emitted when the user picks "Preferences…" (macOS app
  menu, Cmd+,) or "Settings…" (Windows, File menu, Ctrl+,) in the native menu. Sent to the
  `main` window (`emit_to`), received by a global `listen` too.
- Resolution of `"system"`: French when the OS locale starts with `fr`, English otherwise, on
  both sides (`sys-locale` in Rust, `navigator.language` in the webview).
- Mock: stored in `localStorage`.

### Structured errors

`AppError` serialises as `{ kind, message, code, params }`: `code` is a stable string for
user-facing errors (`docs/messages.md`, column "code"), `null` otherwise; `params` is an object of
string values (always present, `{}` when there is none). `kind` and `message` keep their meaning
(message in English). The message of a coded error (`AppError::Coded`) is the bare template of
its code, with no kind prefix (`mailbox_not_ready`: kind `index`, message
`mailbox "<name>" is not ready (<status>)`). Numeric params are plain digits (`folder_cap`:
`count`, `max`); the English message groups them, the UI formats them for its locale.
The UI translates through `error.<code>` and shows the English `message` when `code` is `null` or
unknown to its catalog; it never pattern-matches English text.

### Structured search warnings

`SearchResponse.warnings` becomes `Warning[]` with `Warning { code, params, message }`. Every
warning site in `query/` and `index/` gets a code (`docs/messages.md`); a warning without a
dedicated code uses `code = "other"` with its English `message` (and empty `params`).
Deduplication is by `(code, params)`; for `other`, the message is part of the key, so distinct
free texts are all kept.

### Mailbox status reason

`MailboxInfo.status_reason: StatusReason | null` with `StatusReason` = `cancelled | missing |
modified | incomplete | old_format | unreadable_index | internal`, set whenever `status_message`
is one of the `MSG_*` constants. `status_message` stays (English). The UI reads
`status_reason` only (no more pattern matching on English text) and falls back to
`status_message` when the reason is `null`.

## MCP server (v0.4)

Spec: `docs/superpowers/specs/2026-12-02-mcp-server-design.md`.

- `Settings.mcp` (`McpSettings` in Rust `settings.rs` and TS `types.ts`): `enabled: bool`,
  `token: string | null` (64 hex), `allowed_mailboxes: string[]` (mailbox ids), `allow_writes: bool`,
  `export_dir: string | null`. Missing object in `settings.json` = defaults (serde default).
- Commands: `regenerate_mcp_token()` → `Settings`; `mcp_config_snippets()` → `McpConfigSnippets
  { executable, args, claude_desktop_json, claude_code_command, generic_command }`.
- `Api.pickDirectory()` → `string | null` (native directory dialog; mock returns a fixed path).
- Process mode: `mbox-viewer --mcp --token <token>` (handled in `main` before Tauri starts); the
  server lives in `src-tauri/src/mcp/` and uses the same data directory as the app.
- Audit file: `<logs dir>/mcp-audit.jsonl`, one JSON object per line
  `{ ts, tool, mailbox, args_summary, result, error }`, never message bodies.
- Annotations coexistence: advisory lock file `<mailbox_id>.json.lock` next to the annotations
  file; every store reloads the file when its size or mtime changed since the last read.
