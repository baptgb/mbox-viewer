import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mockApi, resetMock } from "./mock";
import type { IndexingProgress, MailboxInfo } from "./types";

describe("mockApi", () => {
  beforeEach(() => resetMock());
  afterEach(() => vi.useRealTimers());

  it("exposes a ready mailbox with labels and counters", async () => {
    const [mb] = await mockApi.listMailboxes();
    expect(mb?.status).toBe("ready");
    expect(mb?.message_count).toBeGreaterThanOrEqual(40);
    expect(mb?.labels.find((l) => l.label === "Inbox")?.count).toBeGreaterThan(0);
  });

  it("getMessage returns a full detail (thread, headers, inline images)", async () => {
    const [mb] = await mockApi.listMailboxes();
    if (!mb) throw new Error("mailbox expected");
    const r = await mockApi.search(mb.id, "subject:collection", 0, 10);
    const id = r.items[0]?.id ?? -1;
    const d = await mockApi.getMessage(mb.id, id);
    expect(d.html_body).toContain("cid:logo@lumen");
    expect(d.inline_images[0]?.data_url).toMatch(/^data:image\/png;base64,/);
    expect(d.headers.some((h) => h.name === "Message-ID")).toBe(true);
    const thread = await mockApi.search(mb.id, "cornwall", 0, 10);
    const detail = await mockApi.getMessage(mb.id, thread.items[0]?.id ?? -1);
    expect(detail.thread.length).toBe(4);
  });

  it("throws AppError {kind, message, code, params}", async () => {
    await expect(mockApi.getMessage("unknown", 0)).rejects.toEqual({
      kind: "mailbox_not_found",
      message: "mailbox not found: unknown",
      code: null,
      params: {},
    });
    const [mb] = await mockApi.listMailboxes();
    await expect(mockApi.getMessage(mb?.id ?? "", 9999)).rejects.toMatchObject({ kind: "message_not_found" });
  });

  it("simulates the progressive indexing of a new mailbox", async () => {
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

  it("ready mailboxes have no status reason; a cancelled first indexing has reason `cancelled`", async () => {
    vi.useFakeTimers();
    const [mb] = await mockApi.listMailboxes();
    expect(mb?.status_reason).toBeNull();
    const [path] = await mockApi.pickMboxFiles();
    const info = await mockApi.openMailbox(path ?? "");
    expect(info.status_reason).toBeNull();
    await mockApi.cancelIndexing(info.id);
    const after = (await mockApi.listMailboxes()).find((m) => m.id === info.id);
    expect(after).toMatchObject({ status: "error", status_message: "Indexing cancelled", status_reason: "cancelled" });
    await mockApi.reindexMailbox(info.id);
    await vi.advanceTimersByTimeAsync(3500);
    const ready = (await mockApi.listMailboxes()).find((m) => m.id === info.id);
    expect(ready).toMatchObject({ status: "ready", status_message: null, status_reason: null });
  });
});

describe("mockApi settings", () => {
  const KEY = "mbox-viewer.settings";

  it("defaults to the system language when nothing is stored", async () => {
    expect(await mockApi.getSettings()).toEqual({ language: "system" });
  });

  it("persists the settings in localStorage and returns the stored value", async () => {
    expect(await mockApi.setSettings({ language: "fr" })).toEqual({ language: "fr" });
    expect(JSON.parse(window.localStorage.getItem(KEY) ?? "null")).toEqual({ language: "fr" });
    expect(await mockApi.getSettings()).toEqual({ language: "fr" });
  });

  it("ignores corrupted or unknown stored values", async () => {
    window.localStorage.setItem(KEY, "{not json");
    expect(await mockApi.getSettings()).toEqual({ language: "system" });
    window.localStorage.setItem(KEY, JSON.stringify({ language: "de" }));
    expect(await mockApi.getSettings()).toEqual({ language: "system" });
  });

  it("onOpenSettings subscribes without ever firing", async () => {
    const cb = vi.fn();
    const off = await mockApi.onOpenSettings(cb);
    off();
    expect(cb).not.toHaveBeenCalled();
  });
});
