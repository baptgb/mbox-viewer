// Mail sources the app opens (v0.5): mbox files, single messages (.eml, Apple Mail .emlx) and
// folders of messages. The backend decides what a path is; the frontend only groups the message
// files opened together so that they become one mailbox (`open_messages`).

import { t } from "../i18n";

/** Extensions offered by the file dialog. Folders are picked through `Api.pickFolder`. */
export const MAIL_FILE_EXTENSIONS = ["mbox", "mbx", "eml", "emlx"] as const;

const MESSAGE_FILE = /\.(eml|emlx)$/i;

/** Filters of the native file dialog (the name follows the interface language). */
export function mailFileFilters(): { name: string; extensions: string[] }[] {
  return [{ name: t("dialog.mailFiles"), extensions: [...MAIL_FILE_EXTENSIONS] }];
}

/** A single message file (.eml or .emlx). */
export function isMessageFile(path: string): boolean {
  return MESSAGE_FILE.test(path.trim());
}

/** One backend call: `open_mailbox(path)` or `open_messages(paths)`. */
export type OpenRequest = { type: "path"; path: string } | { type: "messages"; paths: string[] };

/**
 * Turns the paths opened at once (dialog, drop, `open-files`) into backend calls, in order: one
 * `path` per path, except the message files when there are several of them, which form a single
 * `messages` request at the place of the first one (several .eml at once = one mailbox). Nothing
 * else is checked here: a folder may contain a dot, so the backend decides and refuses the rest.
 */
export function planOpen(paths: readonly string[]): OpenRequest[] {
  const unique = [...new Set(paths.filter((p) => p.trim() !== ""))];
  const messages = unique.filter(isMessageFile);
  const out: OpenRequest[] = [];
  let grouped = false;
  for (const path of unique) {
    if (messages.length > 1 && isMessageFile(path)) {
      if (!grouped) out.push({ type: "messages", paths: messages });
      grouped = true;
    } else {
      out.push({ type: "path", path });
    }
  }
  return out;
}
