import { afterEach, describe, expect, it } from "vitest";
import type { MailboxInfo, StatusReason } from "../api/types";
import { setLang } from "../i18n";
import { indexNeedsRebuild, mailboxLabel, needsAutoRebuild, statusText } from "./mailbox";

type M = Pick<MailboxInfo, "status" | "status_reason" | "status_message">;
const mb = (status: MailboxInfo["status"], status_reason: StatusReason | null, status_message: string | null = null): M => ({
  status,
  status_reason,
  status_message,
});

describe("mailbox status reason", () => {
  afterEach(() => setLang("en"));

  it("translates every reason through stale.<reason>, in English and French", () => {
    setLang("en");
    expect(statusText(mb("stale", "modified", "File modified since indexing"))).toMatch(/^The file has changed/);
    expect(statusText(mb("stale", "old_format"))).toMatch(/earlier version/);
    expect(statusText(mb("stale", "incomplete"))).toMatch(/did not finish/);
    expect(statusText(mb("stale", "unreadable_index"))).toMatch(/cannot be read/);
    expect(statusText(mb("error", "cancelled"))).toMatch(/cancelled/);
    expect(statusText(mb("error", "internal"))).toMatch(/internal error/);
    expect(statusText(mb("missing", "missing"))).toMatch(/can't be found/);
    setLang("fr");
    expect(statusText(mb("stale", "modified"))).toMatch(/^Le fichier a été modifié/);
    expect(statusText(mb("stale", "old_format"))).toMatch(/version précédente/);
    expect(statusText(mb("error", "cancelled"))).toMatch(/annulée/);
  });

  it("reads status_reason only: the English message is a fallback when there is no reason", () => {
    // no pattern matching on the English text any more
    expect(statusText(mb("stale", null, "Index format outdated"))).toBe("Index format outdated");
    expect(statusText(mb("error", null, "disk on fire"))).toBe("disk on fire");
    expect(statusText(mb("error", null, null))).toBeNull();
    expect(needsAutoRebuild(mb("stale", null, "Index format outdated"))).toBe(false);
  });

  it("automatic rebuild for an outdated format or incomplete indexing only", () => {
    expect(needsAutoRebuild(mb("stale", "old_format"))).toBe(true);
    expect(needsAutoRebuild(mb("stale", "incomplete"))).toBe(true);
    expect(needsAutoRebuild(mb("stale", "unreadable_index"))).toBe(false);
    expect(needsAutoRebuild(mb("stale", "modified"))).toBe(false);
    expect(needsAutoRebuild(mb("error", "cancelled"))).toBe(false);
  });

  it("an index to rebuild although the file did not change", () => {
    expect(indexNeedsRebuild(mb("stale", "old_format"))).toBe(true);
    expect(indexNeedsRebuild(mb("stale", "incomplete"))).toBe(true);
    expect(indexNeedsRebuild(mb("stale", "unreadable_index"))).toBe(true);
    expect(indexNeedsRebuild(mb("stale", "modified"))).toBe(false);
    expect(indexNeedsRebuild(mb("stale", null))).toBe(false);
    expect(indexNeedsRebuild(mb("error", "incomplete"))).toBe(false);
  });
});

describe("folder sources", () => {
  afterEach(() => setLang("en"));

  it("translates the reasons of a folder that can no longer be imported", () => {
    setLang("en");
    expect(statusText(mb("error", "no_mail_files"))).toMatch(/no longer contains any \.eml/);
    expect(statusText(mb("error", "too_many_files"))).toMatch(/more mail files than the app can import/);
    setLang("fr");
    expect(statusText(mb("error", "no_mail_files"))).toMatch(/ne contient plus aucun fichier/);
  });

  it("tells a selection of files apart from the whole folder", () => {
    setLang("en");
    expect(mailboxLabel({ name: "archive", selected_files: null })).toBe("archive");
    expect(mailboxLabel({ name: "archive", selected_files: 3 })).toBe("archive (3 files)");
    expect(mailboxLabel({ name: "archive", selected_files: 1 })).toBe("archive (1 file)");
    setLang("fr");
    expect(mailboxLabel({ name: "archive", selected_files: 3 })).toBe("archive (3 fichiers)");
  });
});
