import type { MailboxInfo, StatusReason } from "../api/types";
import { t, tn } from "../i18n";

type WithReason = Pick<MailboxInfo, "status" | "status_reason" | "status_message">;

/** Index unusable although the file has not changed: rebuilt without waiting for a click. */
const AUTO_REBUILD: ReadonlySet<StatusReason> = new Set(["old_format", "incomplete"]);
/** Index to rebuild although the file has not changed (badge "Index needs rebuilding"). */
const REBUILD: ReadonlySet<StatusReason> = new Set(["old_format", "incomplete", "unreadable_index"]);

/**
 * Translated explanation of the mailbox status, read from `status_reason` only (`stale.<reason>`
 * keys, codes of docs/messages.md); the English `status_message` when there is no reason, null when
 * there is neither.
 */
export function statusText(m: Pick<MailboxInfo, "status_reason" | "status_message">): string | null {
  if (m.status_reason) return t(`stale.${m.status_reason}`);
  return m.status_message;
}

/** A `stale` index to rebuild although the file itself has not changed. */
export function indexNeedsRebuild(m: WithReason): boolean {
  return m.status === "stale" && m.status_reason !== null && REBUILD.has(m.status_reason);
}

/**
 * Index to rebuild without waiting for a click: built by an earlier version (format changed) or
 * interrupted indexing (app quit, cancellation). The file itself has not changed.
 */
export function needsAutoRebuild(m: WithReason): boolean {
  return m.status === "stale" && m.status_reason !== null && AUTO_REBUILD.has(m.status_reason);
}

/**
 * Name shown for a mailbox: a selection of message files carries its number of files, so that it
 * is not confused with the whole folder, which has the same name.
 */
export function mailboxLabel(m: Pick<MailboxInfo, "name" | "selected_files">): string {
  return m.selected_files != null ? tn("sidebar.selection", m.selected_files, { name: m.name }) : m.name;
}
