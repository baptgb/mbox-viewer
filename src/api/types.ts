// Miroir TypeScript des DTO Rust (serde, snake_case). Source de vérité : src-tauri/src/*.rs.
// Ne pas renommer un champ ici sans modifier le Rust correspondant (et inversement).

export interface AppError {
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
  /** Secondes Unix UTC, null si inconnue. */
  date: number | null;
  from: Address[];
  to: Address[];
  cc: Address[];
  subject: string;
  preview: string;
  /** HTML échappé, correspondances dans <b>…</b>. */
  snippet: string | null;
  has_attachment: boolean;
  attachment_count: number;
  attachment_names: string[];
  labels: string[];
  size: number;
}

export interface SearchResponse {
  total: number;
  items: MessageSummary[];
  highlight_terms: string[];
  warnings: string[];
  took_ms: number;
}

export interface LabelCount {
  label: string;
  count: number;
}

export interface Suggestion {
  value: string;
  count: number;
}

export type IndexingPhase = "scanning" | "indexing" | "committing" | "done" | "cancelled" | "failed";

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

export interface MailboxInfo {
  id: string;
  path: string;
  name: string;
  size_bytes: number;
  modified_at: number;
  status: MailboxStatus;
  status_message: string | null;
  message_count: number;
  error_count: number;
  indexed_at: number | null;
  date_min: number | null;
  date_max: number | null;
  labels: LabelCount[];
  progress: IndexingProgress | null;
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
  /** HTML brut, à assainir (DOMPurify) avant affichage dans un iframe sandbox. */
  html_body: string | null;
  attachments: Attachment[];
  inline_images: InlineImage[];
  thread: MessageSummary[];
}

/** Noms des événements émis par le backend (tauri `emit`). */
export const EVENTS = {
  indexingProgress: "indexing-progress", // payload: IndexingProgress
  mailboxUpdated: "mailbox-updated", // payload: MailboxInfo
  openFiles: "open-files", // payload: string[] (chemins .mbox à ouvrir : menu, association, argv)
} as const;
