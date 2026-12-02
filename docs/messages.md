# User-facing backend messages and codes (authoritative)

The Rust backend emits these exact English strings together with a stable **code** and named
**params** (see `docs/contracts.md`, "i18n layer (v0.3)"). The frontend translates codes through
`src/i18n.ts` (keys `error.<code>`, `warning.<code>`, `stale.<reason>`) and falls back to the
English text. The mock (`src/api/mock*.ts`) produces the same codes, params and texts.

## `AppError` (`src-tauri/src/error.rs`, `Display`)

| Variant | Message |
|---|---|
| `Io` | `I/O: {0}` |
| `MailboxNotFound` | `mailbox not found: {0}` |
| `MessageNotFound` | `message not found: {0}` |
| `AttachmentNotFound` | `attachment not found: {0}` |
| `InvalidQuery` | `invalid query: {0}` |
| `Index` | `index: {0}` |
| `Parse` | `parse: {0}` |
| `Cancelled` | `indexing cancelled` |
| `Other` | `{0}` |

## Mailbox `status_message` (`src-tauri/src/state.rs`, `MSG_*`)

| Constant | `status_reason` | Message |
|---|---|---|
| `MSG_CANCELLED` | `cancelled` | `Indexing cancelled` |
| `MSG_MISSING` | `missing` | `File not found` |
| `MSG_MODIFIED` | `modified` | `File modified since indexing` |
| `MSG_INCOMPLETE` | `incomplete` | `Indexing incomplete` |
| `MSG_OLD_FORMAT` | `old_format` | `Index format outdated` |
| `MSG_UNREADABLE_INDEX` | `unreadable_index` | `Index unreadable` |
| `MSG_INTERNAL` | `internal` | `Internal error during indexing` |

Other constants: `UNREADABLE_SUBJECT` = `(unreadable message)`, `TRUNCATION_MARKER` =
`[… content truncated …]`, default attachment name `attachment-{n}{ext}`.

## Annotations (`src-tauri/src/annotations.rs`, `state.rs`), `AppError::Coded` of kind `other` unless noted

The message of a coded error is the bare template below, with no kind prefix (`mailbox_not_ready`
has kind `index` but no `index: ` prefix). The mock builds the same text (`src/api/mockMessages.ts`).

| Situation | code | params | Message |
|---|---|---|---|
| empty name | `name_empty` | | `The name cannot be empty` |
| name too long | `name_too_long` | `max` | `The name cannot exceed {max} characters` |
| control character | `name_control_chars` | | `The name cannot contain control characters` |
| quotation marks | `name_quotes` | | `The name cannot contain quotation marks` |
| duplicate tag | `tag_exists` | `name` | `A tag named "{name}" already exists` |
| duplicate folder | `folder_exists` | `name` | `A folder named "{name}" already exists` |
| invalid color | `invalid_color` | `color`, `max` | `Invalid color: {color} (expected 0 to {max})` |
| unknown tag id | `tag_not_found` | `id` | `Tag not found: {id}` |
| unknown folder id | `folder_not_found` | `id` | `Folder not found: {id}` |
| folder cap | `folder_cap` | `count`, `max` (plain digits) | `Too many results ({count}) for a folder (max {max})` |
| mailbox not ready (kind `index`) | `mailbox_not_ready` | `name`, `status` | `mailbox "{name}" is not ready ({status})` |
| attachment opening declined | `attachment_open_declined` | | `attachment opening not confirmed` |
| indexing could not start | `indexing_start_failed` | `error` | `indexing could not start: {error}` |
| `set_settings`: `mcp.export_dir` not an absolute path to an existing directory, or the disk root, the home folder, a folder under a hidden folder of the home folder, an autostart folder (LaunchAgents, LaunchDaemons, StartupItems, Windows Startup), or inside the app data or logs folders | `invalid_export_dir` | | `The export directory must be an absolute path to an existing directory, other than the disk root, the home folder or the app data folders` |
| `export_mcp_bundle`: `Settings.mcp.enabled` is false | `mcp_disabled` | | `The MCP server is turned off: turn it on before exporting the Claude Desktop extension` |
| `export_mcp_bundle`: the app runs translocated (`/AppTranslocation/`) or from a mounted volume (`/Volumes/`: disk image or external disk) | `bundle_temporary_location` | | `Mbox Viewer is running from a quarantined download, a disk image or an external disk: move it to the Applications folder and open it from there before exporting the Claude Desktop extension` |

## Search warnings (`SearchResponse.warnings`, shown as chips)

| Situation | code | params | Message |
|---|---|---|---|
| unknown tag name | `unknown_tag` | `name` | `Unknown tag: "{name}"` |
| unknown folder name | `unknown_folder` | `name` | `Unknown folder: "{name}"` |
| unclosed parenthesis | `unclosed_paren` | | `Unclosed parenthesis` |
| unclosed brace | `unclosed_brace` | | `Unclosed brace` |
| unclosed quotation marks | `unclosed_quotes` | | `Unclosed quotation marks (phrase runs to the end of the query)` |
| stray closing parenthesis | `stray_close_paren` | | `Closing parenthesis without an opening one (ignored)` |
| stray closing brace | `stray_close_brace` | | `Closing brace without an opening one (ignored)` |
| nesting too deep | `nesting_too_deep` | `max` | `Nesting too deep: groups flattened beyond {max} levels` |
| OR without left operand | `or_missing_left` | | `OR without a left operand (ignored)` |
| OR without right operand | `or_missing_right` | | `OR without a right operand (ignored)` |
| invalid date | `invalid_date` | `op`, `value` | `Invalid date for {op}: "{value}"` |
| invalid duration | `invalid_duration` | `op`, `value` | `Invalid duration for {op}: "{value}"` |
| invalid size | `invalid_size` | `op`, `value` | `Invalid size for {op}: "{value}"` |
| unknown operator | `unknown_operator` | `op` | `Unknown operator "{op}:" (searched as text)` |
| missing value | `missing_value` | `op` | `Missing value for {op}: (ignored)` |
| unsupported operator value | `unsupported_value` | `op`, `value` | `Unsupported value for {op}: "{value}" (ignored)` |
| prefix highlight limited | `prefix_highlight_limited` | `term` | `Highlighting of "{term}*" is limited to the most frequent matches` |
| any other warning | `other` | | free wording, English, short, no trailing period |
| `has:nouserlabels` | `other` | | `has:nouserlabels is not supported (ignored)` |
| term without letter or digit (term in the text only) | `other` | | `Term ignored (no letter or digit): "<term>"` |
| prefix too broad in a phrase (words in the text only) | `other` | | `Prefix "<words>*" too broad in a phrase: results may be incomplete` |

Every warning site of `src-tauri/src/query/` and `src-tauri/src/index/` (and the unknown tag /
folder resolution of the annotations layer) carries one of the codes above; the `other` rows list
the sites without a dedicated code (no params, English text only). Codes and templates live in
`src-tauri/src/messages.rs` (a test checks them against this file). Deduplication is by
`(code, params)`; for `other`, the message is part of the key, so distinct texts are all kept.

## Native menus

Localised at runtime through `locale::current` (`src-tauri/src/locale.rs`, single resolution
point): the `language` setting wins; `system` follows the system locale (`sys-locale`): French when
it starts with `fr`, English otherwise. `set_settings` rebuilds the menu immediately. Both tables
live in `src-tauri/src/lib.rs`. The native dialogs (File > Open, "Save attachment", risky
attachment confirmation in `src-tauri/src/commands/mod.rs`) follow the same language.
Settings item: "Preferences…" / "Préférences…" (macOS application menu, Cmd+,), "Settings…" /
"Paramètres…" (File menu on Windows and Linux, Ctrl+,).
