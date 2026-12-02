import { describe, expect, it } from "vitest";
import { buildMainMessages } from "./mockData";
import { mockSearch } from "./mockSearch";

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
    expect(r.warnings).toEqual(['Unknown operator "foo:" (searched as text)']);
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
    expect(decimal.warnings).toEqual(['Invalid size for larger: "1.5M"']);
    expect(decimal.total).toBe(messages.length);
    expect(mockSearch(messages, "larger:1536K", 0, 200, "date_desc", NOW).items.every((m) => m.size > 1536 * 1024)).toBe(true);
    expect(mockSearch(messages, "smaller:10MB", 0, 200, "date_desc", NOW).warnings).toEqual([]);
  });
});
