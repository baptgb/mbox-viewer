// Point d'accès unique au backend. Les composants n'importent QUE ce module.
// En dehors de Tauri (navigateur, Playwright), l'implémentation mock est utilisée.

import type {
  IndexingProgress,
  MailboxInfo,
  MessageDetail,
  SearchResponse,
  SortOrder,
  Suggestion,
} from "./types";

export type Unsubscribe = () => void;

export interface Api {
  openMailbox(path: string): Promise<MailboxInfo>;
  listMailboxes(): Promise<MailboxInfo[]>;
  removeMailbox(mailboxId: string): Promise<void>;
  reindexMailbox(mailboxId: string): Promise<MailboxInfo>;
  cancelIndexing(mailboxId: string): Promise<void>;
  search(
    mailboxId: string,
    query: string,
    offset: number,
    limit: number,
    sort?: SortOrder,
  ): Promise<SearchResponse>;
  getMessage(mailboxId: string, id: number): Promise<MessageDetail>;
  getRawMessage(mailboxId: string, id: number): Promise<string>;
  saveAttachment(mailboxId: string, id: number, attachmentIndex: number, destPath: string): Promise<void>;
  openAttachment(mailboxId: string, id: number, attachmentIndex: number): Promise<void>;
  suggestSenders(mailboxId: string, prefix: string): Promise<Suggestion[]>;

  /** Dialogue natif de sélection de fichiers .mbox ; [] si annulé. */
  pickMboxFiles(): Promise<string[]>;
  /**
   * Dialogue natif « Enregistrer sous », ouvert dans le dossier Téléchargements ; null si annulé.
   * `defaultFileName` doit être un nom de base déjà assaini (voir `safeFileName`).
   */
  pickSavePath(defaultFileName: string): Promise<string | null>;
  /** Ouvre une URL http(s)/mailto dans le navigateur ou le client mail par défaut. */
  openExternal(url: string): Promise<void>;

  onIndexingProgress(cb: (p: IndexingProgress) => void): Promise<Unsubscribe>;
  onMailboxUpdated(cb: (m: MailboxInfo) => void): Promise<Unsubscribe>;
  onOpenFiles(cb: (paths: string[]) => void): Promise<Unsubscribe>;
  /** Chemins de fichiers déposés sur la fenêtre (drag-and-drop natif). */
  onDropFiles(cb: (paths: string[]) => void): Promise<Unsubscribe>;
  /** Survol de la fenêtre par des fichiers glissés : true à l'entrée, false à la sortie ou au dépôt. */
  onDragHover(cb: (active: boolean) => void): Promise<Unsubscribe>;
}

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

let impl: Api | null = null;

export async function getApi(): Promise<Api> {
  if (impl) return impl;
  if (isTauri()) {
    impl = (await import("./tauri")).tauriApi;
  } else {
    impl = (await import("./mock")).mockApi;
  }
  return impl;
}

export * from "./types";
