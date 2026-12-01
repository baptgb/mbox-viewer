// Implémentation mock de l'API (navigateur, tests vitest, E2E Playwright).
// Deux mailboxes : « Tous les messages » (prête, ~45 messages) et « Projets 2019 », ouverte via
// pickMboxFiles, dont l'indexation est simulée (~3 s d'événements indexing-progress).
//
// Contrôle depuis la console / Playwright : `window.__mboxMock.openFiles([...])`,
// `window.__mboxMock.reset({ empty: true })`. Paramètre d'URL `?mock=empty` : démarrage sans mailbox.

import { safeFileName } from "../lib/attachments";
import { fold } from "../lib/fold";
import type { Api, Unsubscribe } from "./index";
import { MockAnnotations } from "./mockAnnotations";
import {
  ARCHIVE_MAILBOX_PATH,
  MAIN_MAILBOX_PATH,
  buildArchiveMessages,
  buildMainMessages,
  type MockMessage,
} from "./mockData";
import { mockSearch, mockSearchIds } from "./mockSearch";
import type {
  AnnotationsView,
  AppError,
  IndexingProgress,
  LabelCount,
  MailboxInfo,
  MessageDetail,
  MessageSummary,
  Suggestion,
} from "./types";

const INDEXING_DURATION_MS = 3000;
const INDEXING_STEPS = 20;

interface MockMailbox {
  info: MailboxInfo;
  messages: MockMessage[];
  timer: ReturnType<typeof setTimeout> | null;
  /** Tags et dossiers virtuels (en mémoire, propres à la mailbox). */
  ann: MockAnnotations;
}

type Listener<T> = (payload: T) => void;

const listeners = {
  progress: new Set<Listener<IndexingProgress>>(),
  updated: new Set<Listener<MailboxInfo>>(),
  openFiles: new Set<Listener<string[]>>(),
};

const mailboxes = new Map<string, MockMailbox>();

function appError(kind: AppError["kind"], message: string): AppError {
  return { kind, message };
}

function mailboxId(path: string): string {
  // FNV-1a 32 bits : identifiant stable par chemin (le backend utilise blake3).
  let h = 0x811c9dc5;
  for (let i = 0; i < path.length; i++) {
    h ^= path.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return `mock-${h.toString(16).padStart(8, "0")}`;
}

function basename(path: string): string {
  const file = path.split(/[\\/]/).pop() ?? path;
  return file.replace(/\.(mbox|mbx)$/i, "") || file;
}

function labelCounts(messages: readonly MockMessage[]): LabelCount[] {
  const counts = new Map<string, number>();
  for (const m of messages) for (const l of m.summary.labels) counts.set(l, (counts.get(l) ?? 0) + 1);
  return [...counts].map(([label, count]) => ({ label, count })).sort((x, y) => y.count - x.count);
}

function readyInfo(path: string, messages: MockMessage[], now: number): MailboxInfo {
  const dates = messages.map((m) => m.summary.date).filter((d): d is number => d !== null);
  return {
    id: mailboxId(path),
    path,
    name: basename(path),
    size_bytes: messages.reduce((n, m) => n + m.summary.size, 0),
    modified_at: Math.floor(now / 1000) - 86400 * 3,
    status: "ready",
    status_message: null,
    message_count: messages.length,
    error_count: 0,
    indexed_at: Math.floor(now / 1000) - 3600,
    date_min: dates.length ? Math.min(...dates) : null,
    date_max: dates.length ? Math.max(...dates) : null,
    labels: labelCounts(messages),
    progress: null,
  };
}

function clone<T>(v: T): T {
  return structuredClone(v);
}

function emitUpdated(mb: MockMailbox) {
  const info = clone(mb.info);
  for (const cb of listeners.updated) cb(info);
}

function emitProgress(p: IndexingProgress) {
  for (const cb of listeners.progress) cb(clone(p));
}

function startIndexing(mb: MockMailbox) {
  if (mb.timer) clearTimeout(mb.timer);
  const total = mb.info.size_bytes;
  const count = mb.messages.length;
  const started = Date.now();
  mb.info = {
    ...mb.info,
    status: "indexing",
    status_message: null,
    message_count: 0,
    labels: [],
    progress: {
      mailbox_id: mb.info.id,
      phase: "scanning",
      bytes_read: 0,
      total_bytes: total,
      messages: 0,
      errors: 0,
      elapsed_ms: 0,
      message: null,
    },
  };
  let step = 0;
  const tick = () => {
    step++;
    const ratio = Math.min(1, step / INDEXING_STEPS);
    const phase: IndexingProgress["phase"] = step < 2 ? "scanning" : step < INDEXING_STEPS ? "indexing" : "committing";
    const progress: IndexingProgress = {
      mailbox_id: mb.info.id,
      phase,
      bytes_read: Math.round(total * ratio),
      total_bytes: total,
      messages: Math.round(count * ratio),
      errors: 0,
      elapsed_ms: Date.now() - started,
      message: null,
    };
    mb.info = { ...mb.info, progress };
    emitProgress(progress);
    if (step < INDEXING_STEPS) {
      mb.timer = setTimeout(tick, INDEXING_DURATION_MS / INDEXING_STEPS);
      return;
    }
    mb.timer = null;
    emitProgress({ ...progress, phase: "done", elapsed_ms: Date.now() - started });
    mb.info = { ...readyInfo(mb.info.path, mb.messages, Date.now()), indexed_at: Math.floor(Date.now() / 1000) };
    emitUpdated(mb);
  };
  mb.timer = setTimeout(tick, INDEXING_DURATION_MS / INDEXING_STEPS);
}

/**
 * Réindexation d'une mailbox prête dont le fichier n'a pas changé (contrat `reindex_mailbox`) :
 * elle reste `ready` et consultable, `progress` renseigné jusqu'au remplacement de l'index.
 */
function startReindex(mb: MockMailbox) {
  if (mb.timer) clearTimeout(mb.timer);
  const total = mb.info.size_bytes;
  const count = mb.messages.length;
  const started = Date.now();
  let step = 0;
  const progressAt = (phase: IndexingProgress["phase"], ratio: number): IndexingProgress => ({
    mailbox_id: mb.info.id,
    phase,
    bytes_read: Math.round(total * ratio),
    total_bytes: total,
    messages: Math.round(count * ratio),
    errors: 0,
    elapsed_ms: Date.now() - started,
    message: null,
  });
  mb.info = { ...mb.info, progress: progressAt("scanning", 0) };
  const tick = () => {
    step++;
    const ratio = Math.min(1, step / INDEXING_STEPS);
    const progress = progressAt(step < INDEXING_STEPS ? "indexing" : "committing", ratio);
    mb.info = { ...mb.info, progress };
    emitProgress(progress);
    if (step < INDEXING_STEPS) {
      mb.timer = setTimeout(tick, INDEXING_DURATION_MS / INDEXING_STEPS);
      return;
    }
    mb.timer = null;
    emitProgress({ ...progress, phase: "done" });
    mb.info = { ...mb.info, progress: null, indexed_at: Math.floor(Date.now() / 1000) };
    emitUpdated(mb);
  };
  mb.timer = setTimeout(tick, INDEXING_DURATION_MS / INDEXING_STEPS);
}

function getMailbox(id: string): MockMailbox {
  const mb = mailboxes.get(id);
  if (!mb) throw appError("mailbox_not_found", `Mailbox introuvable : ${id}`);
  return mb;
}

function getMsg(mb: MockMailbox, id: number): MockMessage {
  const msg = mb.messages[id];
  if (!msg) throw appError("message_not_found", `Message ${id} introuvable`);
  return msg;
}

function rawSource(m: MockMessage): string {
  const head = m.headers.map((h) => `${h.name}: ${h.value}`).join("\r\n");
  const parts = [`From ${m.summary.from[0]?.address ?? "MAILER-DAEMON"} ${m.date_raw ?? ""}`, head, ""];
  if (m.html_body || m.attachments.length) {
    parts.push("--mock", "Content-Type: text/plain; charset=utf-8", "", m.text_body ?? "");
    if (m.html_body) parts.push("--mock", "Content-Type: text/html; charset=utf-8", "", m.html_body);
    for (const att of m.attachments) {
      parts.push(
        "--mock",
        `Content-Type: ${att.mime_type}; name="${att.filename ?? ""}"`,
        `Content-Disposition: ${att.is_inline ? "inline" : "attachment"}; filename="${att.filename ?? ""}"`,
        ...(att.content_id ? [`Content-ID: ${att.content_id}`] : []),
        "Content-Transfer-Encoding: base64",
        "",
        "(contenu binaire omis dans le mode démo)",
      );
    }
    parts.push("--mock--");
  } else {
    parts.push(m.text_body ?? "");
  }
  return parts.join("\r\n");
}

/** Exemples de la mailbox principale : deux tags et un dossier créé depuis une recherche. */
function seedAnnotations(ann: MockAnnotations, messages: readonly MockMessage[]) {
  const todo = ann.createTag("À traiter", 1);
  const atlas = ann.createTag("Client Atlas", 11);
  const ids = (pred: (labels: string[]) => boolean) => messages.filter((m) => pred(m.summary.labels)).map((m) => m.summary.id);
  ann.setMessageTags(ids((l) => l.includes("Projets/Atlas")), [atlas], []);
  ann.setMessageTags(ids((l) => l.includes("Unread") && !l.some((x) => x.startsWith("Catégorie"))), [todo], []);
  const query = "subject:annecy";
  const folder = ann.createFolder("Voyages", query);
  ann.addToFolder(folder, mockSearchIds(messages, query));
}

function decorate(mb: MockMailbox, summary: MessageSummary): MessageSummary {
  return { ...summary, ...mb.ann.decorate(summary.id) };
}

function addMailbox(path: string, messages: MockMessage[], ready: boolean): MockMailbox {
  const ann = new MockAnnotations(() => messages.length);
  if (path === MAIN_MAILBOX_PATH) seedAnnotations(ann, messages);
  const mb: MockMailbox = { info: readyInfo(path, messages, Date.now()), messages, timer: null, ann };
  mailboxes.set(mb.info.id, mb);
  if (!ready) startIndexing(mb);
  return mb;
}

/** Réinitialise l'état du mock (tests, E2E). */
export function resetMock(options: { empty?: boolean } = {}) {
  for (const mb of mailboxes.values()) if (mb.timer) clearTimeout(mb.timer);
  mailboxes.clear();
  if (!options.empty) addMailbox(MAIN_MAILBOX_PATH, buildMainMessages(Date.now()), true);
}

function initialEmpty(): boolean {
  try {
    return typeof window !== "undefined" && new URLSearchParams(window.location.search).get("mock") === "empty";
  } catch {
    return false;
  }
}

resetMock({ empty: initialEmpty() });

function annotationsView(mb: MockMailbox): AnnotationsView {
  return mb.ann.view(mb.info.id);
}

/**
 * Mutation d'annotations. `needsIndex` : les assignations (tags/dossiers des messages) exigent une
 * mailbox prête (contrat : erreur `index` sinon) ; le CRUD des tags et dossiers reste possible.
 */
function mutate(mailboxId: string, fn: (ann: MockAnnotations) => void, needsIndex = false): AnnotationsView {
  const mb = getMailbox(mailboxId);
  if (needsIndex && mb.info.status !== "ready") {
    throw appError("index", `la mailbox « ${mb.info.name} » n'est pas prête (${mb.info.status})`);
  }
  fn(mb.ann);
  return annotationsView(mb);
}

export const mockApi: Api = {
  async openMailbox(path) {
    if (!/\.(mbox|mbx)$/i.test(path)) throw appError("io", `Format non pris en charge : ${path}`);
    if (/introuvable|missing/i.test(path)) throw appError("io", `Fichier introuvable : ${path}`);
    const existing = mailboxes.get(mailboxId(path));
    if (existing) return clone(existing.info);
    const messages = path === MAIN_MAILBOX_PATH ? buildMainMessages(Date.now()) : buildArchiveMessages(Date.now());
    return clone(addMailbox(path, messages, false).info);
  },

  async listMailboxes() {
    return [...mailboxes.values()].map((mb) => clone(mb.info));
  },

  async removeMailbox(mailboxId) {
    const mb = getMailbox(mailboxId);
    if (mb.timer) clearTimeout(mb.timer);
    mailboxes.delete(mailboxId);
  },

  async reindexMailbox(mailboxId) {
    const mb = getMailbox(mailboxId);
    if (mb.info.status === "ready") startReindex(mb);
    else startIndexing(mb);
    return clone(mb.info);
  },

  async cancelIndexing(mailboxId) {
    const mb = mailboxes.get(mailboxId);
    if (!mb || !mb.timer) return;
    clearTimeout(mb.timer);
    mb.timer = null;
    const progress = mb.info.progress;
    if (progress) emitProgress({ ...progress, phase: "cancelled" });
    // réindexation d'une mailbox prête : l'ancien index est conservé
    mb.info =
      mb.info.status === "ready"
        ? { ...mb.info, progress: null }
        : { ...mb.info, status: "error", status_message: "Indexation annulée", progress: null };
    emitUpdated(mb);
  },

  async search(mailboxId, query, offset, limit, sort) {
    const mb = getMailbox(mailboxId);
    if (mb.info.status !== "ready") return { total: 0, items: [], highlight_terms: [], warnings: [], took_ms: 0 };
    return mockSearch(mb.messages, query, offset, limit, sort ?? "date_desc", Date.now(), mb.ann);
  },

  async getMessage(mailboxId, id): Promise<MessageDetail> {
    const mb = getMailbox(mailboxId);
    const m = getMsg(mb, id);
    const thread = mb.messages
      .filter((x) => x.summary.thread_id === m.summary.thread_id)
      .map((x) => decorate(mb, x.summary))
      .sort((x, y) => (x.date ?? 0) - (y.date ?? 0));
    return clone({
      summary: decorate(mb, m.summary),
      bcc: [],
      reply_to: [],
      in_reply_to: m.in_reply_to,
      references: m.references,
      date_raw: m.date_raw,
      headers: m.headers,
      text_body: m.text_body,
      html_body: m.html_body,
      attachments: m.attachments,
      inline_images: m.inline_images,
      thread,
      truncated: m.truncated,
    });
  },

  async getRawMessage(mailboxId, id) {
    return rawSource(getMsg(getMailbox(mailboxId), id));
  },

  async saveAttachment(mailboxId, id, attachmentIndex) {
    const m = getMsg(getMailbox(mailboxId), id);
    const att = m.attachments[attachmentIndex];
    if (!att) throw appError("attachment_not_found", `Pièce jointe ${attachmentIndex} introuvable`);
    // le backend ouvre le dialogue « Enregistrer sous » (Téléchargements, nom assaini) et retourne le chemin écrit
    return `/Users/camille/Downloads/${safeFileName(att.filename, `piece-jointe-${attachmentIndex + 1}`)}`;
  },

  async openAttachment(mailboxId, id, attachmentIndex) {
    const m = getMsg(getMailbox(mailboxId), id);
    if (!m.attachments[attachmentIndex]) throw appError("attachment_not_found", `Pièce jointe ${attachmentIndex} introuvable`);
  },

  async suggestSenders(mailboxId, prefix): Promise<Suggestion[]> {
    const mb = getMailbox(mailboxId);
    const p = fold(prefix.trim());
    const counts = new Map<string, number>();
    for (const m of mb.messages) {
      for (const f of m.summary.from) {
        const addr = f.address ?? "";
        if (!addr) continue;
        if (!p || fold(addr).startsWith(p) || fold(f.name ?? "").split(/\s+/).some((w) => w.startsWith(p))) {
          counts.set(addr, (counts.get(addr) ?? 0) + 1);
        }
      }
    }
    return [...counts]
      .map(([value, count]) => ({ value, count }))
      .sort((x, y) => y.count - x.count || x.value.localeCompare(y.value))
      .slice(0, 10);
  },

  async pickMboxFiles() {
    return [ARCHIVE_MAILBOX_PATH];
  },

  async openExternal(url) {
    if (typeof window !== "undefined") window.open(url, "_blank", "noopener");
  },

  async copyText(text) {
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(text);
        return;
      } catch {
        // permission refusée (document sans focus…) : repli ci-dessous
      }
    }
    if (typeof document !== "undefined" && typeof document.execCommand === "function") {
      const area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      if (ok) return;
    }
    throw appError("other", "Impossible de copier dans le presse-papiers");
  },

  async getAnnotations(mailboxId) {
    return annotationsView(getMailbox(mailboxId));
  },

  async createTag(mailboxId, name, color) {
    return mutate(mailboxId, (ann) => void ann.createTag(name, color));
  },

  async updateTag(mailboxId, tagId, patch) {
    return mutate(mailboxId, (ann) => ann.updateTag(tagId, patch));
  },

  async deleteTag(mailboxId, tagId) {
    return mutate(mailboxId, (ann) => ann.deleteTag(tagId));
  },

  async createFolder(mailboxId, name, query) {
    return mutate(mailboxId, (ann) => void ann.createFolder(name, query ?? null));
  },

  async renameFolder(mailboxId, folderId, name) {
    return mutate(mailboxId, (ann) => ann.renameFolder(folderId, name));
  },

  async deleteFolder(mailboxId, folderId) {
    return mutate(mailboxId, (ann) => ann.deleteFolder(folderId));
  },

  async setMessageTags(mailboxId, ids, add, remove) {
    return mutate(mailboxId, (ann) => ann.setMessageTags(ids, add, remove), true);
  },

  async addToFolder(mailboxId, folderId, ids) {
    return mutate(mailboxId, (ann) => ann.addToFolder(folderId, ids), true);
  },

  async removeFromFolder(mailboxId, folderId, ids) {
    return mutate(mailboxId, (ann) => ann.removeFromFolder(folderId, ids), true);
  },

  async addSearchToFolder(mailboxId, folderId, query) {
    const mb = getMailbox(mailboxId);
    return mutate(mailboxId, (ann) => ann.addSearchResults(folderId, mockSearchIds(mb.messages, query, Date.now(), ann)), true);
  },

  async onMailtoRequested(): Promise<Unsubscribe> {
    // Navigateur : HtmlBody intercepte lui-même les clics mailto: ; l'événement n'est jamais émis.
    return () => {};
  },

  async onIndexingProgress(cb): Promise<Unsubscribe> {
    listeners.progress.add(cb);
    return () => listeners.progress.delete(cb);
  },

  async onMailboxUpdated(cb): Promise<Unsubscribe> {
    listeners.updated.add(cb);
    return () => listeners.updated.delete(cb);
  },

  async onOpenFiles(cb): Promise<Unsubscribe> {
    listeners.openFiles.add(cb);
    return () => listeners.openFiles.delete(cb);
  },

  async onDragHover(cb): Promise<Unsubscribe> {
    if (typeof window === "undefined") return () => {};
    // compteur : dragenter/dragleave sont émis pour chaque élément survolé
    let depth = 0;
    const hasFiles = (e: DragEvent) => Array.from(e.dataTransfer?.types ?? []).includes("Files");
    const enter = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth++;
      cb(true);
    };
    const leave = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) cb(false);
    };
    const drop = () => {
      depth = 0;
      cb(false);
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  },

  async onDropFiles(cb): Promise<Unsubscribe> {
    // Navigateur : pas de chemin réel, on fabrique un chemin à partir du nom du fichier déposé.
    if (typeof window === "undefined") return () => {};
    const over = (e: DragEvent) => e.preventDefault();
    const drop = (e: DragEvent) => {
      e.preventDefault();
      const files = Array.from(e.dataTransfer?.files ?? []);
      if (files.length) cb(files.map((f) => `/Users/camille/Desktop/${f.name}`));
    };
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragover", over);
      window.removeEventListener("drop", drop);
    };
  },
};

/** Simule l'événement backend `open-files` (menu Fichier › Ouvrir, association .mbox). */
export function emitMockOpenFiles(paths: string[]) {
  for (const cb of listeners.openFiles) cb([...paths]);
}

if (typeof window !== "undefined") {
  (window as unknown as { __mboxMock?: unknown }).__mboxMock = {
    openFiles: emitMockOpenFiles,
    reset: resetMock,
  };
}
