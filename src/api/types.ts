// TypeScript mirror of the Rust DTOs (serde, snake_case). Source of truth: src-tauri/src/*.rs.
// Do not rename a field here without changing the corresponding Rust code (and vice versa).

/** Structured error. `code`/`params` are set for user-facing errors (see docs/messages.md); the UI
 *  translates known codes through i18n and falls back to `message` (English). */
export interface AppError {
  /** Stable identifier for translation, or null for errors without a dedicated code. */
  code: string | null;
  /** Named parameters of the message (all values are strings). */
  params: Record<string, string>;
  kind:
    | "io"
    | "mailbox_not_found"
    | "message_not_found"
    | "attachment_not_found"
    | "invalid_query"
    | "index"
    | "parse"
    | "cancelled"
    | "other";
  message: string;
}

export interface Address {
  name: string | null;
  address: string | null;
}

export interface Attachment {
  index: number;
  filename: string | null;
  mime_type: string;
  size: number;
  content_id: string | null;
  is_inline: boolean;
}

export interface Header {
  name: string;
  value: string;
}

export type SortOrder = "date_desc" | "date_asc" | "relevance";

export interface MessageSummary {
  id: number;
  message_id: string | null;
  thread_id: string;
  /** Unix seconds UTC, null if unknown. */
  date: number | null;
  from: Address[];
  to: Address[];
  cc: Address[];
  subject: string;
  preview: string;
  /** HTML-escaped, matches wrapped in <b>…</b>. */
  snippet: string | null;
  has_attachment: boolean;
  attachment_count: number;
  attachment_names: string[];
  labels: string[];
  size: number;
  /** Applied tags (annotations layer). */
  tag_ids: string[];
  /** Virtual folders containing the message. */
  folder_ids: string[];
  /**
   * Search results only (v0.6): true when the message matches the query only through the text of
   * its attachments. Missing (get_message, older backend) = false.
   */
  attachment_match?: boolean;
  /**
   * Search results only (v0.6): fields in which a positive text term of the query matched, in
   * `MatchField` order, without duplicates (Rust `index::MessageSummary::matched_in`). Empty or
   * missing outside search results and for a query without positive text terms.
   */
  matched_in?: MatchField[];
}

/**
 * Field of `MessageSummary.matched_in`, named after the query operators: `filename` is the
 * attachment names, `attachment` the text extracted from the attachments.
 */
export type MatchField = "subject" | "from" | "to" | "cc" | "bcc" | "body" | "filename" | "label" | "attachment";

/** A query warning: stable `code` + `params` for translation, `message` in English as a fallback. */
export interface Warning {
  code: string;
  params: Record<string, string>;
  message: string;
}

export interface SearchResponse {
  total: number;
  items: MessageSummary[];
  highlight_terms: string[];
  warnings: Warning[];
  took_ms: number;
}

export interface LabelCount {
  label: string;
  count: number;
}

/**
 * Grouping of `get_statistics` (v0.6). Bucket keys: `sender` the lowercase sender address,
 * `domain` its domain, `month` `YYYY-MM` (UTC), `label` the Gmail label, `weekday` `1` (Monday)
 * to `7` (Sunday), UTC.
 */
export type StatisticsGroupBy = "sender" | "domain" | "month" | "label" | "weekday";

export interface StatisticsBucket {
  key: string;
  count: number;
}

/** Answer of `get_statistics`: message counts of the results of a query, grouped by `group_by`. */
export interface Statistics {
  /** Number of messages matching the query (all of them, not only those in `buckets`). */
  total: number;
  group_by: StatisticsGroupBy;
  /**
   * At most `limit` buckets (1..100), largest count first (ties by key); for `month`, the most
   * recent months with messages, and for `weekday` the days with messages, both in key order.
   * Messages without a date are in no `month` or `weekday` bucket.
   */
  buckets: StatisticsBucket[];
  /** Number of distinct keys before the `limit` cut (Rust `index::Stats`; the mock may omit it). */
  distinct?: number;
  /** Matching messages without a value for the grouping: no sender address, unknown date, no label. */
  missing?: number;
  /** Parser and translation warnings of the query, as in `SearchResponse.warnings`. */
  warnings?: Warning[];
}

export interface Suggestion {
  value: string;
  count: number;
}

/** `extracting` (v0.8): a zip entry or a `.gz` file is decompressed before it is read. */
export type IndexingPhase = "queued" | "extracting" | "scanning" | "indexing" | "committing" | "done" | "cancelled" | "failed";

export interface IndexingProgress {
  mailbox_id: string;
  phase: IndexingPhase;
  bytes_read: number;
  total_bytes: number;
  messages: number;
  errors: number;
  elapsed_ms: number;
  message: string | null;
}

export type MailboxStatus = "indexing" | "ready" | "missing" | "stale" | "error";

export type StatusReason =
  | "cancelled"
  | "missing"
  | "modified"
  | "incomplete"
  | "old_format"
  | "unreadable_index"
  | "internal"
  | "no_mail_files"
  | "too_many_files"
  | "not_enough_disk_space";

/** Interface language preference: "system" follows the OS locale. */
export type Language = "system" | "en" | "fr";

/** Policy of the local MCP server (spec: docs/superpowers/specs/2026-12-02-mcp-server-design.md). */
export interface McpSettings {
  enabled: boolean;
  /**
   * Owned by the backend: 64 lowercase hex characters (32 bytes from the OS RNG), generated when
   * `enabled` turns true with no token, changed only by `regenerate_mcp_token`, kept while
   * disabled; null until first enabled. `set_settings` ignores the value sent by the frontend.
   * A stored value that is not 64 hex characters means disabled.
   */
  token: string | null;
  /** Ids of the mailboxes the agent may see. */
  allowed_mailboxes: string[];
  /** Tags and folders changes allowed. */
  allow_writes: boolean;
  /**
   * Directory where attachments may be written; null = attachments cannot be exported. Picked
   * through `Api.pickDirectory` only; `set_settings` stores its canonical form and rejects anything
   * but an absolute path to an existing directory other than the disk root, the home folder or a
   * folder inside the app data or logs directories (code `invalid_export_dir`).
   */
  export_dir: string | null;
}

export interface Settings {
  language: Language;
  mcp: McpSettings;
}

/**
 * Ready-to-copy client configurations for the MCP server. The token travels in the environment
 * variable `MBOX_VIEWER_MCP_TOKEN`, never in argv: `args` is `["--mcp"]`, `claude_desktop_json` has
 * `{ command, args, env: { MBOX_VIEWER_MCP_TOKEN } }`.
 */
export interface McpConfigSnippets {
  /** How the Claude Desktop bundle (.mcpb) is obtained: "export" from the app (always, in the app). */
  bundle_hint: "download" | "export";
  /** Absolute path of the running app binary. */
  executable: string;
  args: string[];
  claude_desktop_json: string;
  /** `claude mcp add --scope user mbox-viewer -e MBOX_VIEWER_MCP_TOKEN=<t> -- <exe> --mcp` (empty when `executable_warning` is `unquotable_path`). */
  claude_code_command: string;
  /** `MBOX_VIEWER_MCP_TOKEN=<t> <exe> --mcp` (cmd.exe `set` form on Windows; empty when `unquotable_path`). */
  generic_command: string;
  /** Why a copied configuration may stop working (the UI shows a warning above the copy buttons); null when the location is durable. */
  executable_warning: McpExecutableWarning | null;
}

/**
 * `translocated`: macOS App Translocation (path changes after a reboot); `removable_volume`: run from
 * a mounted disk image or an external disk (`/Volumes/`, or `/media/` and `/run/media/` on Linux: gone
 * on eject); `dev_build`: development build; `unquotable_path` (Windows):
 * the path contains `"`, `%`, `$` or a backtick, so the command snippets are empty (the JSON stays valid).
 */
export type McpExecutableWarning = "translocated" | "removable_volume" | "dev_build" | "unquotable_path";

/**
 * Source of a mailbox (v0.5): an mbox file, or messages imported into an mbox file owned by the
 * app (a single `.eml`, a single Apple Mail `.emlx`, a folder of them, or several message files
 * opened at once). v0.8: `maildir` (a Maildir folder, its subfolders become labels), `archive_zip`
 * (an mbox entry of a zip archive such as a Gmail Takeout export, or the joined parts of a split
 * export), `gzip` (a gzip-compressed mbox file: `.mbox.gz`, `.mbx.gz`, or `.gz` without an inner extension).
 */
export type MailboxKind = "mbox" | "eml" | "emlx" | "folder" | "maildir" | "archive_zip" | "gzip";

/** Kind of an entry of a zip archive (`list_archive`, v0.8). */
export type ArchiveEntryKind = "mbox" | "gzip_mbox";

/** A mailbox entry of a zip archive: `name` is its full name inside the archive (`/` separators). */
export interface ArchiveEntry {
  name: string;
  /** Uncompressed size in bytes (for a `gzip_mbox`, the size of the `.gz` data). */
  size: number;
  kind: ArchiveEntryKind;
}

/** One entry of an `archive_zip` mailbox (v0.8): the zip file and the entry name inside it. */
export interface ArchivePart {
  path: string;
  entry: string;
}

/** Answer of `list_archive(path)` (v0.8): the `.mbox` / `.mbx` and `.mbox.gz` / `.mbx.gz` entries, anywhere inside, sorted by name. */
export interface ArchiveListing {
  entries: ArchiveEntry[];
}

export interface MailboxInfo {
  id: string;
  /** Source path as opened by the user (mbox file, message file or folder), never the import. */
  path: string;
  name: string;
  kind: MailboxKind;
  size_bytes: number;
  modified_at: number;
  status: MailboxStatus;
  /** English text for logs and fallback display. */
  status_message: string | null;
  /** Stable reason for the `stale` / `error` / `missing` status, translated by the UI. */
  status_reason: StatusReason | null;
  message_count: number;
  error_count: number;
  indexed_at: number | null;
  date_min: number | null;
  date_max: number | null;
  labels: LabelCount[];
  progress: IndexingProgress | null;
  /**
   * Number of files of a selection (several message files opened at once, `folder` kind), null
   * otherwise: tells a selection from the whole folder, which has the same name.
   */
  selected_files: number | null;
  /**
   * Warnings about the source (v0.8), such as `takeout_split_part` for one part of a split Takeout
   * export opened alone; translated through `warning.<code>`. Always sent, empty for most mailboxes.
   */
  warnings: Warning[];
  /**
   * Entries of an `archive_zip` mailbox in join order (v0.8): one, or the parts of a split export.
   * Always sent, empty for the other kinds.
   */
  archive_parts: ArchivePart[];
}

export interface InlineImage {
  content_id: string;
  mime_type: string;
  data_url: string;
}

export interface MessageDetail {
  summary: MessageSummary;
  bcc: Address[];
  reply_to: Address[];
  in_reply_to: string | null;
  references: string[];
  date_raw: string | null;
  headers: Header[];
  text_body: string | null;
  /** Raw HTML, to be sanitized (DOMPurify) before being displayed in a sandboxed iframe. */
  html_body: string | null;
  attachments: Attachment[];
  inline_images: InlineImage[];
  thread: MessageSummary[];
  /**
    * Message larger than 64 MiB: headers, body and inline images come from its beginning only
    * (to be reported in the reading pane). `attachments` is read from the whole message up to 256 MiB.
    * Always sent by the backend; missing = `false` (mock).
   */
  truncated?: boolean;
}

/** Names of the events emitted by the backend (tauri `emit`). */
export const EVENTS = {
  indexingProgress: "indexing-progress", // payload: IndexingProgress
  mailboxUpdated: "mailbox-updated", // payload: MailboxInfo
  openFiles: "open-files", // payload: string[] (mailbox paths to open: menu, file association, argv)
  /** Click on a mailto: link in the HTML body (intercepted on the Rust side on macOS): the UI copies the address. */
  mailtoRequested: "mailto-requested", // payload: { address: string }
  /** The native menu asked to show the settings panel (Preferences… / Settings…). */
  openSettings: "open-settings", // payload: none
} as const;

// --- Annotations layer (virtual folders, tags) -------------------------------------------------
// Spec: docs/superpowers/specs/2026-12-01-annotations-design.md

export interface TagInfo {
  id: string;
  name: string;
  /** Index in TAG_COLORS (0..15). */
  color: number;
  count: number;
}

/**
 * Kind of a virtual folder (v0.7): `static` = membership edited by hand; `dynamic` = saved search,
 * its membership is the result of `query` at its last refresh (contracts: "Dynamic folders and
 * export (v0.7)"). Folders of older annotations files load as `static`.
 */
export type FolderKind = "static" | "dynamic";

/** Last refresh failure of a dynamic folder: coded like an `AppError` (docs/messages.md). */
export interface FolderRefreshError {
  code: string;
  params: Record<string, string>;
  message: string;
}

export interface FolderInfo {
  id: string;
  name: string;
  /**
   * Static folder: original query if it was created from a search. Dynamic folder: its query
   * (never null).
   */
  query: string | null;
  count: number;
  created_at: number;
  /** v0.7, always sent. */
  kind: FolderKind;
  /** Dynamic folders: time of the last refresh, successful or not (Unix milliseconds); omitted before the first one. */
  refreshed_at?: number;
  /**
   * Dynamic folders: never refreshed, or the pair (index generation, annotations revision) recorded
   * at the last refresh differs from the current one; omitted when false.
   */
  stale?: boolean;
  /** Dynamic folders: last refresh failure (the folder keeps its previous messages); omitted after a success. */
  refresh_error?: FolderRefreshError;
}

export interface AnnotationsView {
  mailbox_id: string;
  tags: TagInfo[];
  folders: FolderInfo[];
}

/** Answer of `preview_query_count` (v0.7): live count of a dynamic folder query. */
export interface QueryCount {
  total: number;
  warnings: Warning[];
}

/** Format of `export_messages_to_file` (v0.7), Rust `export::ExportFormat`. */
export type ExportFormat = "mbox" | "eml_zip";

/** Messages exported by `export_messages_to_file`: exactly one selector. */
export type ExportSelection = { ids: number[] } | { folder_id: string } | { query: string };

/** Answer of `export_messages_to_file` (Rust `export::ExportOutcome`): `bytes` = size of the written file. */
export interface ExportResult {
  path: string;
  messages: number;
  bytes: number;
}

/** Fixed palette of 16 colors (index = `TagInfo.color`). `fg` is the text color readable on `bg`. */
export const TAG_COLORS: ReadonlyArray<{ key: string; bg: string; fg: string }> = [
  { key: "red", bg: "#ef4444", fg: "#ffffff" },
  { key: "orange", bg: "#f97316", fg: "#ffffff" },
  { key: "amber", bg: "#f59e0b", fg: "#1f1300" },
  { key: "yellow", bg: "#eab308", fg: "#1f1a00" },
  { key: "lime", bg: "#84cc16", fg: "#111a00" },
  { key: "green", bg: "#22c55e", fg: "#ffffff" },
  { key: "emerald", bg: "#10b981", fg: "#ffffff" },
  { key: "teal", bg: "#14b8a6", fg: "#ffffff" },
  { key: "cyan", bg: "#06b6d4", fg: "#ffffff" },
  { key: "sky", bg: "#0ea5e9", fg: "#ffffff" },
  { key: "blue", bg: "#3b82f6", fg: "#ffffff" },
  { key: "indigo", bg: "#6366f1", fg: "#ffffff" },
  { key: "violet", bg: "#8b5cf6", fg: "#ffffff" },
  { key: "purple", bg: "#a855f7", fg: "#ffffff" },
  { key: "pink", bg: "#ec4899", fg: "#ffffff" },
  { key: "rose", bg: "#f43f5e", fg: "#ffffff" },
];
