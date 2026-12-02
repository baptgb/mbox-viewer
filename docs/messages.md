# User-facing backend messages (authoritative, English)

The Rust backend emits these exact strings. The frontend (`src/lib/errors.ts`, `src/lib/mailbox.ts`)
and the mock (`src/api/mock*.ts`) recognise them with anchored patterns and translate them through
`src/i18n.ts` (fr/en). Any change here must be applied on both sides.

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

| Constant | Message |
|---|---|
| `MSG_CANCELLED` | `Indexing cancelled` |
| `MSG_MISSING` | `File not found` |
| `MSG_MODIFIED` | `File modified since indexing` |
| `MSG_INCOMPLETE` | `Indexing incomplete` |
| `MSG_OLD_FORMAT` | `Index format outdated` |
| `MSG_UNREADABLE_INDEX` | `Index unreadable` |
| `MSG_INTERNAL` | `Internal error during indexing` |

Other constants: `UNREADABLE_SUBJECT` = `(unreadable message)`, `TRUNCATION_MARKER` =
`[… content truncated …]`, default attachment name `attachment-{n}{ext}`.

## Annotations (`src-tauri/src/annotations.rs`, `state.rs`), `AppError::Other` unless noted

| Situation | Message |
|---|---|
| empty name | `The name cannot be empty` |
| name too long | `The name cannot exceed {max} characters` |
| control character | `The name cannot contain control characters` |
| quotation marks | `The name cannot contain quotation marks` |
| duplicate tag | `A tag named "{name}" already exists` |
| duplicate folder | `A folder named "{name}" already exists` |
| invalid color | `Invalid color: {color} (expected 0 to {max})` |
| unknown tag id | `Tag not found: {id}` |
| unknown folder id | `Folder not found: {id}` |
| folder cap | `Too many results ({n}) for a folder (max {cap})` |
| mailbox not ready (`AppError::Index`) | `mailbox "{name}" is not ready ({status})` |
| attachment opening declined | `attachment opening not confirmed` |

## Search warnings (`SearchResponse.warnings`, shown as chips)

| Situation | Message |
|---|---|
| unknown tag name | `Unknown tag: "{name}"` |
| unknown folder name | `Unknown folder: "{name}"` |
| unclosed parenthesis / brace | `Unclosed parenthesis` / `Unclosed brace` |
| dangling OR | `OR without a left operand (ignored)` / `OR without a right operand (ignored)` |
| invalid date | `Invalid date for {op}: "{value}"` |
| invalid duration | `Invalid duration for {op}: "{value}"` |
| invalid size | `Invalid size for {op}: "{value}"` |
| unknown operator | `Unknown operator "{op}:" (searched as text)` |
| missing value | `Missing value for {op}: (ignored)` |
| other warnings | free wording, English, short, no trailing period |

## Native menus

Localised at runtime from the system locale (`sys-locale`): English by default, French when the
locale starts with `fr`. Both tables live in `src-tauri/src/lib.rs`.
