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

## Annotations (`src-tauri/src/annotations.rs`, `state.rs`), `AppError::Other` unless noted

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
| mailbox not ready (`AppError::Index`) | `mailbox_not_ready` | `name`, `status` | `mailbox "{name}" is not ready ({status})` |
| attachment opening declined | `attachment_open_declined` | | `attachment opening not confirmed` |
| indexing could not start | `indexing_start_failed` | `error` | `indexing could not start: {error}` |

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

The backend agent assigns every remaining warning site to one of these codes (or adds a row here
when none fits, with its English text).

## Native menus

Localised at runtime from the system locale (`sys-locale`): English by default, French when the
locale starts with `fr`. Both tables live in `src-tauri/src/lib.rs`.
