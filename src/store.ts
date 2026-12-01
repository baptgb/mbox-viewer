// État global de l'application (zustand). Toutes les interactions backend passent par getApi().

import { create } from "zustand";
import {
  getApi,
  type IndexingProgress,
  type MailboxInfo,
  type MessageDetail,
  type MessageSummary,
  type SortOrder,
} from "./api";
import { t } from "./i18n";
import { toAppError } from "./lib/errors";
import { pushHistory } from "./lib/query";
import { isStringArray, loadJson, saveJson } from "./lib/storage";

export const PAGE_SIZE = 50;
export const MBOX_EXTENSION = /\.(mbox|mbx)$/i;
const RECENT_MAX = 8;

const KEY_PREFS = "mbox-viewer.prefs";
const KEY_HISTORY = "mbox-viewer.history";
const KEY_RECENT = "mbox-viewer.recent";

export type ToastKind = "info" | "success" | "error";

export interface Toast {
  id: number;
  kind: ToastKind;
  title: string | null;
  message: string;
}

export interface Prefs {
  readerVisible: boolean;
  sort: SortOrder;
  showRemoteImages: boolean;
  lastMailboxId: string | null;
}

const DEFAULT_PREFS: Prefs = {
  readerVisible: true,
  sort: "date_desc",
  showRemoteImages: false,
  lastMailboxId: null,
};

function isPrefs(v: unknown): v is Partial<Prefs> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function loadPrefs(): Prefs {
  const raw = loadJson<Partial<Prefs>>(KEY_PREFS, {}, isPrefs);
  const sort = raw.sort === "date_asc" || raw.sort === "relevance" ? raw.sort : "date_desc";
  return {
    readerVisible: typeof raw.readerVisible === "boolean" ? raw.readerVisible : DEFAULT_PREFS.readerVisible,
    sort,
    showRemoteImages: raw.showRemoteImages === true,
    lastMailboxId: typeof raw.lastMailboxId === "string" ? raw.lastMailboxId : null,
  };
}

export type SearchStatus = "idle" | "loading" | "ready" | "error";
export type DetailStatus = "idle" | "loading" | "ready" | "error";

export interface AppState {
  initialized: boolean;
  mailboxes: MailboxInfo[];
  activeMailboxId: string | null;

  query: string;
  /** Requête correspondant aux résultats affichés. */
  activeQuery: string;
  /** Identifiant de la dernière recherche lancée (change à chaque runSearch, même requête identique). */
  searchGen: number;
  sort: SortOrder;
  pageSize: number;
  results: MessageSummary[];
  total: number;
  highlightTerms: string[];
  warnings: string[];
  tookMs: number;
  searchStatus: SearchStatus;
  searchError: string | null;
  loadingMore: boolean;

  selectedId: number | null;
  openId: number | null;
  detail: MessageDetail | null;
  detailStatus: DetailStatus;
  detailError: string | null;

  readerVisible: boolean;
  showRemoteImages: boolean;
  toasts: Toast[];
  history: string[];
  recentPaths: string[];
  helpOpen: boolean;

  init(): Promise<void>;
  applyProgress(p: IndexingProgress): void;
  applyMailboxUpdate(m: MailboxInfo): void;
  openPaths(paths: readonly string[]): Promise<void>;
  openMailbox(path: string): Promise<void>;
  pickAndOpen(): Promise<void>;
  selectMailbox(id: string): void;
  removeMailbox(id: string): Promise<void>;
  reindexMailbox(id: string): Promise<void>;
  cancelIndexing(id: string): Promise<void>;

  setQuery(q: string): void;
  runSearch(query?: string): Promise<void>;
  loadMore(): Promise<void>;
  setSort(sort: SortOrder): void;
  addHistory(q: string): void;

  select(id: number | null): void;
  moveSelection(delta: number): Promise<void>;
  openMessage(id: number): Promise<void>;
  openSelected(): void;
  closeMessage(): void;

  toggleReader(): void;
  setShowRemoteImages(v: boolean): void;
  setHelpOpen(open: boolean): void;
  pushToast(kind: ToastKind, message: string, title?: string | null): number;
  dismissToast(id: number): void;
  reportError(e: unknown): void;
}

let searchSeq = 0;
let detailSeq = 0;
let toastSeq = 0;

function savePrefs(s: Pick<AppState, "readerVisible" | "sort" | "showRemoteImages" | "activeMailboxId">) {
  const prefs: Prefs = {
    readerVisible: s.readerVisible,
    sort: s.sort,
    showRemoteImages: s.showRemoteImages,
    lastMailboxId: s.activeMailboxId,
  };
  saveJson(KEY_PREFS, prefs);
}

function upsert(list: MailboxInfo[], m: MailboxInfo): MailboxInfo[] {
  const i = list.findIndex((x) => x.id === m.id);
  if (i === -1) return [...list, m];
  const next = list.slice();
  next[i] = m;
  return next;
}

const emptyResults = {
  results: [] as MessageSummary[],
  total: 0,
  highlightTerms: [] as string[],
  warnings: [] as string[],
  tookMs: 0,
  searchStatus: "idle" as SearchStatus,
  searchError: null as string | null,
  loadingMore: false,
  selectedId: null as number | null,
  openId: null as number | null,
  detail: null as MessageDetail | null,
  detailStatus: "idle" as DetailStatus,
  detailError: null as string | null,
};

function initialData() {
  const prefs = loadPrefs();
  return {
    initialized: false,
    mailboxes: [] as MailboxInfo[],
    activeMailboxId: null as string | null,
    query: "",
    activeQuery: "",
    searchGen: 0,
    sort: prefs.sort,
    pageSize: PAGE_SIZE,
    ...emptyResults,
    readerVisible: prefs.readerVisible,
    showRemoteImages: prefs.showRemoteImages,
    toasts: [] as Toast[],
    history: loadJson<string[]>(KEY_HISTORY, [], isStringArray).slice(0, 10),
    recentPaths: loadJson<string[]>(KEY_RECENT, [], isStringArray).slice(0, RECENT_MAX),
    helpOpen: false,
  };
}

export const useStore = create<AppState>()((set, get) => ({
  ...initialData(),

  async init() {
    try {
      const api = await getApi();
      const mailboxes = await api.listMailboxes();
      const last = loadPrefs().lastMailboxId;
      // Une mailbox déjà en cours d'indexation au chargement a été ouverte au lancement de
      // l'application (double-clic sur un .mbox, argument de ligne de commande) : c'est elle que
      // l'utilisateur veut voir, pas la dernière consultée. Les mailboxes restaurées du registre
      // ne sont jamais en indexation (prêtes, obsolètes ou introuvables).
      const active =
        mailboxes.find((m) => m.status === "indexing") ??
        mailboxes.find((m) => m.id === last) ??
        mailboxes.find((m) => m.status === "ready") ??
        mailboxes[0] ??
        null;
      // Une ouverture (`open-files` libéré par ce premier list_mailboxes) peut avoir abouti
      // pendant l'attente : ne pas écraser la mailbox ajoutée ni la sélection qu'elle a faite.
      const opened = get();
      const merged = opened.mailboxes.reduce(upsert, mailboxes);
      if (opened.activeMailboxId !== null) {
        set({ mailboxes: merged, initialized: true });
        return;
      }
      set({ mailboxes: merged, activeMailboxId: active?.id ?? null, initialized: true });
      if (active?.status === "ready") await get().runSearch();
    } catch (e) {
      set({ initialized: true });
      get().reportError(e);
    }
  },

  applyProgress(p) {
    set((s) => ({
      mailboxes: s.mailboxes.map((m) =>
        m.id === p.mailbox_id ? { ...m, progress: p, status: m.status === "ready" ? m.status : "indexing" } : m,
      ),
    }));
  },

  applyMailboxUpdate(m) {
    const prev = get().mailboxes.find((x) => x.id === m.id);
    set((s) => ({ mailboxes: upsert(s.mailboxes, m) }));
    if (prev?.status === "indexing" && m.status === "ready") {
      get().pushToast("success", t("toast.indexed", { name: m.name, count: m.message_count }));
    }
    const s = get();
    if (!s.activeMailboxId) {
      s.selectMailbox(m.id);
      return;
    }
    if (m.id === s.activeMailboxId && m.status === "ready" && prev?.status !== "ready") {
      void s.runSearch();
    }
  },

  async openPaths(paths) {
    for (const path of paths) {
      // mêmes extensions que les dialogues d'ouverture (menu natif et bouton Ouvrir)
      if (MBOX_EXTENSION.test(path.trim())) {
        await get().openMailbox(path);
      } else {
        const name = path.split(/[\\/]/).pop() || path;
        get().pushToast("error", t("toast.unsupported", { name }));
      }
    }
  },

  async openMailbox(path) {
    try {
      const api = await getApi();
      const info = await api.openMailbox(path);
      const recentPaths = [info.path, ...get().recentPaths.filter((p) => p !== info.path)].slice(0, RECENT_MAX);
      saveJson(KEY_RECENT, recentPaths);
      set((s) => ({ mailboxes: upsert(s.mailboxes, info), recentPaths }));
      get().selectMailbox(info.id);
    } catch (e) {
      get().reportError(e);
    }
  },

  async pickAndOpen() {
    try {
      const api = await getApi();
      const paths = await api.pickMboxFiles();
      for (const p of paths) await get().openMailbox(p);
    } catch (e) {
      get().reportError(e);
    }
  },

  selectMailbox(id) {
    searchSeq++;
    detailSeq++;
    set({ activeMailboxId: id, ...emptyResults });
    savePrefs(get());
    const mb = get().mailboxes.find((m) => m.id === id);
    if (mb?.status === "ready") void get().runSearch();
  },

  async removeMailbox(id) {
    const mb = get().mailboxes.find((m) => m.id === id);
    try {
      const api = await getApi();
      await api.removeMailbox(id);
    } catch (e) {
      get().reportError(e);
      return;
    }
    const mailboxes = get().mailboxes.filter((m) => m.id !== id);
    set({ mailboxes });
    if (mb) get().pushToast("info", t("toast.removed", { name: mb.name }));
    if (get().activeMailboxId === id) {
      const next = mailboxes.find((m) => m.status === "ready") ?? mailboxes[0];
      if (next) get().selectMailbox(next.id);
      else {
        searchSeq++;
        set({ activeMailboxId: null, ...emptyResults });
        savePrefs(get());
      }
    }
  },

  async reindexMailbox(id) {
    try {
      const api = await getApi();
      const info = await api.reindexMailbox(id);
      set((s) => ({ mailboxes: upsert(s.mailboxes, info) }));
      if (get().activeMailboxId === id) {
        searchSeq++;
        detailSeq++;
        set({ ...emptyResults });
        if (info.status === "ready") void get().runSearch();
      }
    } catch (e) {
      get().reportError(e);
    }
  },

  async cancelIndexing(id) {
    const mb = get().mailboxes.find((m) => m.id === id);
    try {
      const api = await getApi();
      await api.cancelIndexing(id);
      if (mb) get().pushToast("info", t("toast.cancelled", { name: mb.name }));
    } catch (e) {
      get().reportError(e);
    }
  },

  setQuery(q) {
    set({ query: q });
  },

  async runSearch(query) {
    if (query !== undefined) set({ query });
    const s = get();
    const mailboxId = s.activeMailboxId;
    if (!mailboxId) return;
    const q = (query ?? s.query).trim();
    const seq = ++searchSeq;
    set({ searchStatus: "loading", searchError: null, activeQuery: q, loadingMore: false, searchGen: seq });
    try {
      const api = await getApi();
      const r = await api.search(mailboxId, q, 0, get().pageSize, get().sort);
      if (seq !== searchSeq) return;
      const openId = get().openId;
      set({
        results: r.items,
        total: r.total,
        highlightTerms: r.highlight_terms,
        warnings: r.warnings,
        tookMs: r.took_ms,
        searchStatus: "ready",
        selectedId: openId !== null && r.items.some((m) => m.id === openId) ? openId : null,
      });
    } catch (e) {
      if (seq !== searchSeq) return;
      const err = toAppError(e);
      set({ searchStatus: "error", searchError: err.message, results: [], total: 0, warnings: [] });
    }
  },

  async loadMore() {
    const s = get();
    if (!s.activeMailboxId || s.loadingMore || s.searchStatus !== "ready" || s.results.length >= s.total) return;
    const seq = searchSeq;
    const mailboxId = s.activeMailboxId;
    set({ loadingMore: true });
    try {
      const api = await getApi();
      const r = await api.search(mailboxId, s.activeQuery, s.results.length, s.pageSize, s.sort);
      if (seq !== searchSeq) return;
      set((cur) => {
        const seen = new Set(cur.results.map((m) => m.id));
        return {
          results: [...cur.results, ...r.items.filter((m) => !seen.has(m.id))],
          total: r.total,
          loadingMore: false,
        };
      });
    } catch (e) {
      if (seq !== searchSeq) return;
      set({ loadingMore: false });
      get().reportError(e);
    }
  },

  setSort(sort) {
    set({ sort });
    savePrefs(get());
    void get().runSearch();
  },

  addHistory(q) {
    const history = pushHistory(get().history, q);
    if (history === get().history) return;
    saveJson(KEY_HISTORY, history);
    set({ history });
  },

  select(id) {
    const s = get();
    set({ selectedId: id });
    if (id !== null && (s.readerVisible || s.openId !== null)) void s.openMessage(id);
  },

  async moveSelection(delta) {
    const s = get();
    if (s.results.length === 0) return;
    const current = s.selectedId === null ? -1 : s.results.findIndex((m) => m.id === s.selectedId);
    let index = current === -1 ? (delta > 0 ? 0 : s.results.length - 1) : current + delta;
    if (index >= s.results.length) {
      if (s.results.length < s.total) {
        await s.loadMore();
      }
      index = Math.min(index, get().results.length - 1);
    }
    index = Math.max(0, index);
    const next = get().results[index];
    if (next && next.id !== get().selectedId) get().select(next.id);
    // précharge la page suivante quand on approche de la fin
    if (index >= get().results.length - 5) void get().loadMore();
  },

  async openMessage(id) {
    const mailboxId = get().activeMailboxId;
    if (!mailboxId) return;
    const seq = ++detailSeq;
    set({ openId: id, selectedId: get().results.some((m) => m.id === id) ? id : get().selectedId, detailStatus: "loading", detailError: null });
    try {
      const api = await getApi();
      const detail = await api.getMessage(mailboxId, id);
      if (seq !== detailSeq) return;
      set({ detail, detailStatus: "ready" });
    } catch (e) {
      if (seq !== detailSeq) return;
      set({ detail: null, detailStatus: "error", detailError: toAppError(e).message });
    }
  },

  openSelected() {
    const id = get().selectedId;
    if (id !== null) void get().openMessage(id);
  },

  closeMessage() {
    detailSeq++;
    set({ openId: null, detail: null, detailStatus: "idle", detailError: null });
  },

  toggleReader() {
    set((s) => ({ readerVisible: !s.readerVisible }));
    savePrefs(get());
  },

  setShowRemoteImages(v) {
    set({ showRemoteImages: v });
    savePrefs(get());
  },

  setHelpOpen(open) {
    set({ helpOpen: open });
  },

  pushToast(kind, message, title = null) {
    const id = ++toastSeq;
    set((s) => ({ toasts: [...s.toasts.slice(-4), { id, kind, title, message }] }));
    return id;
  },

  dismissToast(id) {
    set((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) }));
  },

  reportError(e) {
    const err = toAppError(e);
    get().pushToast("error", err.message, t(`error.${err.kind}`));
  },
}));

/** Branche les événements backend sur le store. Retourne la fonction de désabonnement. */
export async function connectBackendEvents(): Promise<() => void> {
  const api = await getApi();
  const store = useStore.getState();
  const offs = await Promise.all([
    api.onIndexingProgress((p) => store.applyProgress(p)),
    api.onMailboxUpdated((m) => useStore.getState().applyMailboxUpdate(m)),
    api.onOpenFiles((paths) => void useStore.getState().openPaths(paths)),
    api.onDropFiles((paths) => void useStore.getState().openPaths(paths)),
  ]);
  return () => {
    for (const off of offs) off();
  };
}

/** Réinitialise le store (tests). */
export function resetStore() {
  searchSeq++;
  detailSeq++;
  useStore.setState(initialData());
}
