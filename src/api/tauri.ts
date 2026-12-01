// Implémentation réelle : commandes Tauri (`invoke`) + événements + dialogues natifs.
// Les noms de commandes et de paramètres (snake_case → camelCase automatique côté Tauri)
// doivent correspondre à src-tauri/src/commands/mod.rs.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { downloadDir, join } from "@tauri-apps/api/path";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";

import type { Api } from "./index";
import {
  EVENTS,
  type IndexingProgress,
  type MailboxInfo,
  type MessageDetail,
  type SearchResponse,
  type SortOrder,
  type Suggestion,
} from "./types";

export const tauriApi: Api = {
  openMailbox: (path) => invoke<MailboxInfo>("open_mailbox", { path }),
  listMailboxes: () => invoke<MailboxInfo[]>("list_mailboxes"),
  removeMailbox: (mailboxId) => invoke<void>("remove_mailbox", { mailboxId }),
  reindexMailbox: (mailboxId) => invoke<MailboxInfo>("reindex_mailbox", { mailboxId }),
  cancelIndexing: (mailboxId) => invoke<void>("cancel_indexing", { mailboxId }),
  search: (mailboxId, query, offset, limit, sort?: SortOrder) =>
    invoke<SearchResponse>("search", { mailboxId, query, offset, limit, sort: sort ?? null }),
  getMessage: (mailboxId, id) => invoke<MessageDetail>("get_message", { mailboxId, id }),
  getRawMessage: (mailboxId, id) => invoke<string>("get_raw_message", { mailboxId, id }),
  saveAttachment: (mailboxId, id, attachmentIndex, destPath) =>
    invoke<void>("save_attachment", { mailboxId, id, attachmentIndex, destPath }),
  openAttachment: (mailboxId, id, attachmentIndex) =>
    invoke<void>("open_attachment", { mailboxId, id, attachmentIndex }),
  suggestSenders: (mailboxId, prefix) => invoke<Suggestion[]>("suggest_senders", { mailboxId, prefix }),

  async pickMboxFiles() {
    const result = await open({
      multiple: true,
      directory: false,
      filters: [{ name: "Mailbox", extensions: ["mbox", "mbx"] }],
    });
    if (!result) return [];
    return Array.isArray(result) ? result : [result];
  },
  async pickSavePath(defaultFileName) {
    // Le dialogue s'ouvre dans le dossier du chemin par défaut : on le fixe nous-mêmes
    // (Téléchargements) plutôt que de laisser un nom de fichier venu de l'email le choisir.
    let defaultPath = defaultFileName;
    try {
      defaultPath = await join(await downloadDir(), defaultFileName);
    } catch {
      // dossier Téléchargements introuvable : le dialogue choisit son dossier par défaut
    }
    const result = await save({ defaultPath });
    return result ?? null;
  },
  openExternal: (url) => openUrl(url),

  onIndexingProgress: (cb) => listen<IndexingProgress>(EVENTS.indexingProgress, (e) => cb(e.payload)),
  onMailboxUpdated: (cb) => listen<MailboxInfo>(EVENTS.mailboxUpdated, (e) => cb(e.payload)),
  onOpenFiles: (cb) => listen<string[]>(EVENTS.openFiles, (e) => cb(e.payload)),
  onDropFiles: (cb) =>
    getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "drop") cb(event.payload.paths);
    }),
  // Le glisser-déposer natif de Tauri intercepte les fichiers : la page ne reçoit pas les
  // événements HTML5 dragenter/dragleave, seul cet événement permet un retour visuel.
  onDragHover: (cb) =>
    getCurrentWebview().onDragDropEvent((event) => {
      const type = event.payload.type;
      if (type === "enter" || type === "over") cb(true);
      else cb(false);
    }),
};
