import type { MailboxInfo } from "../api/types";

/**
 * Reason for a `stale` mailbox, read from `status_message` (`MSG_*` constants of
 * `src-tauri/src/state.rs`, see docs/messages.md): the file really changed, or the index is
 * unusable although the file has not changed.
 */
export type StaleReason = "modified" | "format" | "incomplete" | "unreadable";

const REASONS: Readonly<Record<string, StaleReason>> = {
  "File modified since indexing": "modified",
  "Index format outdated": "format",
  "Indexing incomplete": "incomplete",
  "Index unreadable": "unreadable",
};

/** Reason for a `stale` mailbox ("modified" by default); null for the other statuses. */
export function staleReason(m: Pick<MailboxInfo, "status" | "status_message">): StaleReason | null {
  if (m.status !== "stale") return null;
  return REASONS[m.status_message ?? ""] ?? "modified";
}

/**
 * Index to rebuild without waiting for a click: built by an earlier version (format changed) or
 * interrupted indexing (app quit, cancellation). The file itself has not changed.
 */
export function needsAutoRebuild(m: Pick<MailboxInfo, "status" | "status_message">): boolean {
  const reason = staleReason(m);
  return reason === "format" || reason === "incomplete";
}
