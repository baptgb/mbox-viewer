import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mockApi, resetMock } from "./mock";
import type { IndexingProgress, MailboxInfo } from "./types";

describe("mockApi", () => {
  beforeEach(() => resetMock());
  afterEach(() => vi.useRealTimers());

  it("expose une mailbox prête avec labels et compteurs", async () => {
    const [mb] = await mockApi.listMailboxes();
    expect(mb?.status).toBe("ready");
    expect(mb?.message_count).toBeGreaterThanOrEqual(40);
    expect(mb?.labels.find((l) => l.label === "Inbox")?.count).toBeGreaterThan(0);
  });

  it("getMessage retourne un détail complet (fil, en-têtes, images inline)", async () => {
    const [mb] = await mockApi.listMailboxes();
    if (!mb) throw new Error("mailbox attendue");
    const r = await mockApi.search(mb.id, "subject:collection", 0, 10);
    const id = r.items[0]?.id ?? -1;
    const d = await mockApi.getMessage(mb.id, id);
    expect(d.html_body).toContain("cid:logo@lumen");
    expect(d.inline_images[0]?.data_url).toMatch(/^data:image\/png;base64,/);
    expect(d.headers.some((h) => h.name === "Message-ID")).toBe(true);
    const thread = await mockApi.search(mb.id, "annecy", 0, 10);
    const detail = await mockApi.getMessage(mb.id, thread.items[0]?.id ?? -1);
    expect(detail.thread.length).toBe(4);
  });

  it("lève des AppError {kind, message}", async () => {
    await expect(mockApi.getMessage("inconnu", 0)).rejects.toMatchObject({ kind: "mailbox_not_found" });
    const [mb] = await mockApi.listMailboxes();
    await expect(mockApi.getMessage(mb?.id ?? "", 9999)).rejects.toMatchObject({ kind: "message_not_found" });
  });

  it("simule l'indexation progressive d'une nouvelle mailbox", async () => {
    vi.useFakeTimers();
    const progress: IndexingProgress[] = [];
    const updates: MailboxInfo[] = [];
    const off1 = await mockApi.onIndexingProgress((p) => progress.push(p));
    const off2 = await mockApi.onMailboxUpdated((m) => updates.push(m));
    const [path] = await mockApi.pickMboxFiles();
    const info = await mockApi.openMailbox(path ?? "");
    expect(info.status).toBe("indexing");
    expect((await mockApi.openMailbox(path ?? "")).id).toBe(info.id);
    await vi.advanceTimersByTimeAsync(3500);
    expect(progress.length).toBeGreaterThan(10);
    expect(progress[progress.length - 1]?.phase).toBe("done");
    expect(updates[updates.length - 1]?.status).toBe("ready");
    off1();
    off2();
  });
});
