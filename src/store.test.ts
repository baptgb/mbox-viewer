import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { resetMock } from "./api/mock";
import { setLang } from "./i18n";
import { resetStore, useStore } from "./store";

const s = () => useStore.getState();

describe("store", () => {
  beforeEach(async () => {
    setLang("fr");
    resetMock();
    resetStore();
    await s().init();
  });
  afterEach(() => vi.useRealTimers());

  it("init charge les mailboxes et la première page", () => {
    expect(s().initialized).toBe(true);
    expect(s().activeMailboxId).not.toBeNull();
    expect(s().searchStatus).toBe("ready");
    expect(s().results.length).toBe(s().total);
  });

  it("pagination : loadMore ajoute la page suivante sans doublon", async () => {
    useStore.setState({ pageSize: 10 });
    await s().runSearch("");
    expect(s().results).toHaveLength(10);
    const total = s().total;
    await s().loadMore();
    expect(s().results).toHaveLength(20);
    expect(new Set(s().results.map((m) => m.id)).size).toBe(20);
    while (s().results.length < total) await s().loadMore();
    expect(s().results).toHaveLength(total);
    await s().loadMore(); // plus rien à charger
    expect(s().results).toHaveLength(total);
  });

  it("une nouvelle recherche remplace les résultats", async () => {
    await s().runSearch("from:julien");
    expect(s().activeQuery).toBe("from:julien");
    expect(s().results.every((m) => m.from[0]?.address?.startsWith("julien"))).toBe(true);
    expect(s().highlightTerms).toEqual([]);
    await s().runSearch("tantivy");
    expect(s().highlightTerms).toContain("tantivy");
  });

  it("sélection : déplacement j/k et ouverture du détail", async () => {
    await s().moveSelection(1);
    const first = s().results[0];
    expect(s().selectedId).toBe(first?.id);
    // volet de lecture visible → le message est ouvert
    await vi.waitFor(() => expect(s().detailStatus).toBe("ready"));
    expect(s().detail?.summary.id).toBe(first?.id);
    await s().moveSelection(1);
    expect(s().selectedId).toBe(s().results[1]?.id);
    await s().moveSelection(-5);
    expect(s().selectedId).toBe(first?.id);
    s().closeMessage();
    expect(s().openId).toBeNull();
    expect(s().detail).toBeNull();
  });

  it("volet masqué : la sélection n'ouvre pas, Entrée ouvre", async () => {
    s().toggleReader();
    expect(s().readerVisible).toBe(false);
    await s().moveSelection(1);
    expect(s().openId).toBeNull();
    s().openSelected();
    expect(s().openId).toBe(s().selectedId);
    expect(JSON.parse(localStorage.getItem("mbox-viewer.prefs") ?? "{}").readerVisible).toBe(false);
  });

  it("toasts : ajout, fermeture et erreurs AppError", async () => {
    const id = s().pushToast("info", "Bonjour");
    expect(s().toasts.map((x) => x.message)).toContain("Bonjour");
    s().dismissToast(id);
    expect(s().toasts).toHaveLength(0);
    await s().openMessage(99999);
    expect(s().detailStatus).toBe("error");
    s().reportError({ kind: "io", message: "Fichier verrouillé" });
    expect(s().toasts[s().toasts.length - 1]).toMatchObject({ kind: "error", title: "Erreur de lecture du fichier", message: "Fichier verrouillé" });
  });

  it("openPaths refuse les fichiers non .mbox", async () => {
    await s().openPaths(["/tmp/notes.txt"]);
    expect(s().toasts[s().toasts.length - 1]?.message).toBe("notes.txt n'est pas un fichier .mbox");
  });

  it("historique : 10 requêtes max, persistées", () => {
    for (let i = 0; i < 12; i++) s().addHistory(`q${i}`);
    expect(s().history).toHaveLength(10);
    expect(JSON.parse(localStorage.getItem("mbox-viewer.history") ?? "[]")[0]).toBe("q11");
  });

  it("ouvrir une nouvelle mailbox suit l'indexation puis recherche", async () => {
    vi.useFakeTimers();
    const { connectBackendEvents } = await import("./store");
    const off = await connectBackendEvents();
    await s().pickAndOpen();
    const active = s().mailboxes.find((m) => m.id === s().activeMailboxId);
    expect(active?.status).toBe("indexing");
    await vi.advanceTimersByTimeAsync(1000);
    expect(s().mailboxes.find((m) => m.id === active?.id)?.progress?.bytes_read).toBeGreaterThan(0);
    await vi.advanceTimersByTimeAsync(2500);
    expect(s().mailboxes.find((m) => m.id === active?.id)?.status).toBe("ready");
    expect(s().toasts.some((x) => x.kind === "success")).toBe(true);
    expect(s().recentPaths[0]).toMatch(/Projets 2019\.mbox$/);
    off();
  });

  it("retirer la mailbox active bascule sur une autre ou vide l'état", async () => {
    const id = s().activeMailboxId ?? "";
    await s().removeMailbox(id);
    expect(s().mailboxes).toHaveLength(0);
    expect(s().activeMailboxId).toBeNull();
    expect(s().results).toHaveLength(0);
  });
});
