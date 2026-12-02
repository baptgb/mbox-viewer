import { describe, expect, it } from "vitest";
import { buildMainMessages } from "./mockData";
import { pushUnique } from "./mockMessages";
import { mockSearch } from "./mockSearch";
import type { Warning } from "./types";

const NOW = new Date(2026, 11, 1, 18, 0).getTime();
const messages = buildMainMessages(NOW);
const subjects = (q: string, sort: "date_desc" | "relevance" = "date_desc") =>
  mockSearch(messages, q, 0, 200, sort, NOW).items.map((m) => m.subject);

describe("mockSearch", () => {
  it("empty query → all messages, newest first", () => {
    const r = mockSearch(messages, "", 0, 200, "date_desc", NOW);
    expect(r.total).toBe(messages.length);
    const dates = r.items.map((m) => m.date ?? 0);
    expect([...dates].sort((x, y) => y - x)).toEqual(dates);
  });

  it("free text ignores accents and case", () => {
    expect(subjects("RESUME")).toEqual(subjects("résumé"));
    expect(subjects("resume").length).toBeGreaterThanOrEqual(3);
  });

  it("from:, to:, subject:, has:attachment, label:, is: operators", () => {
    expect(subjects("from:liam").every((s) => s.length > 0)).toBe(true);
    expect(mockSearch(messages, "from:liam", 0, 200, "date_desc", NOW).items.every((m) =>
      m.from.some((f) => f.address?.startsWith("liam")),
    )).toBe(true);
    expect(subjects("to:michael")).toContain("Re: Q3 report: draft for review");
    expect(subjects("subject:invoice")).toEqual(["Your invoice #2024-118 is ready"]);
    expect(mockSearch(messages, "has:attachment", 0, 200, "date_desc", NOW).items.every((m) => m.has_attachment)).toBe(true);
    expect(subjects('label:"Category Promotions"')).toHaveLength(2);
    expect(mockSearch(messages, "is:unread", 0, 200, "date_desc", NOW).items.every((m) => m.labels.includes("Unread"))).toBe(true);
    expect(subjects("in:sent").every((s) => s.startsWith("Re:"))).toBe(true);
  });

  it("negation and exact phrases", () => {
    const withAtt = subjects("has:attachment").length;
    const withoutPdf = subjects("has:attachment -filename:pdf").length;
    expect(withoutPdf).toBeLessThan(withAtt);
    expect(subjects('"indexes inverted"')).toEqual([]);
    expect(subjects('"inverted indexes"').length).toBeGreaterThan(0);
  });

  it("OR and unknown operator (warning)", () => {
    expect(subjects("subject:cornwall OR subject:christmas").length).toBe(6);
    const r = mockSearch(messages, "foo:bar", 0, 10, "date_desc", NOW);
    expect(r.warnings).toEqual([
      { code: "unknown_operator", params: { op: "foo" }, message: 'Unknown operator "foo:" (searched as text)' },
    ]);
  });

  it("pagination, highlight_terms and snippet with <b>", () => {
    const p1 = mockSearch(messages, "", 0, 10, "date_desc", NOW);
    const p2 = mockSearch(messages, "", 10, 10, "date_desc", NOW);
    expect(p1.items).toHaveLength(10);
    expect(p2.items[0]?.id).not.toBe(p1.items[0]?.id);
    const r = mockSearch(messages, "tantivy", 0, 10, "relevance", NOW);
    expect(r.highlight_terms).toContain("tantivy");
    expect(r.items[0]?.subject).toMatch(/tantivy/);
    // the snippet comes from the body: null if the term only appears in the subject
    const withSnippet = r.items.filter((m) => m.snippet !== null);
    expect(withSnippet.length).toBeGreaterThan(0);
    expect(withSnippet.every((m) => /<b>tantivy<\/b>/i.test(m.snippet ?? ""))).toBe(true);
  });

  it("dates and sizes", () => {
    expect(mockSearch(messages, "newer_than:1d", 0, 200, "date_desc", NOW).items.every((m) => (m.date ?? 0) > NOW / 1000 - 86400)).toBe(true);
    expect(mockSearch(messages, "larger:2M", 0, 200, "date_desc", NOW).items.every((m) => m.size > 2 * 1024 * 1024)).toBe(true);
    expect(subjects("before:2000/01/01")).toEqual([]);
    // like the Rust parser: no decimals, condition ignored with a warning
    const decimal = mockSearch(messages, "larger:1.5M", 0, 200, "date_desc", NOW);
    expect(decimal.warnings).toEqual([
      { code: "invalid_size", params: { op: "larger", value: "1.5M" }, message: 'Invalid size for larger: "1.5M"' },
    ]);
    expect(decimal.total).toBe(messages.length);
    expect(mockSearch(messages, "larger:1536K", 0, 200, "date_desc", NOW).items.every((m) => m.size > 1536 * 1024)).toBe(true);
    expect(mockSearch(messages, "smaller:10MB", 0, 200, "date_desc", NOW).warnings).toEqual([]);
  });

  it("every warning carries the code, params and English text of docs/messages.md", () => {
    const warnings = (q: string) => mockSearch(messages, q, 0, 10, "date_desc", NOW).warnings;
    expect(warnings('subject:""')).toEqual([
      { code: "missing_value", params: { op: "subject" }, message: "Missing value for subject: (ignored)" },
    ]);
    expect(warnings("has:wings")).toEqual([
      { code: "unsupported_value", params: { op: "has", value: "wings" }, message: 'Unsupported value for has: "wings" (ignored)' },
    ]);
    expect(warnings("is:sleepy")).toEqual([
      { code: "unsupported_value", params: { op: "is", value: "sleepy" }, message: 'Unsupported value for is: "sleepy" (ignored)' },
    ]);
    expect(warnings("after:someday")).toEqual([
      { code: "invalid_date", params: { op: "after", value: "someday" }, message: 'Invalid date for after: "someday"' },
    ]);
    expect(warnings("newer_than:soon")).toEqual([
      { code: "invalid_duration", params: { op: "newer_than", value: "soon" }, message: 'Invalid duration for newer_than: "soon"' },
    ]);
  });

  it("warnings are deduplicated by (code, params)", () => {
    const r = mockSearch(messages, "foo:a foo:b bar:c larger:x larger:x", 0, 10, "date_desc", NOW);
    expect(r.warnings.map((w) => [w.code, w.params])).toEqual([
      ["unknown_operator", { op: "foo" }],
      ["unknown_operator", { op: "bar" }],
      ["invalid_size", { op: "larger", value: "x" }],
    ]);
  });

  it("dedup of `other` warnings keeps distinct free texts", () => {
    const list: Warning[] = [];
    pushUnique(list, { code: "other", params: {}, message: "First text" });
    pushUnique(list, { code: "other", params: {}, message: "Second text" });
    pushUnique(list, { code: "other", params: {}, message: "First text" });
    expect(list.map((w) => w.message)).toEqual(["First text", "Second text"]);
  });
});
