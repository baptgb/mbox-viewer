import { describe, expect, it } from "vitest";
import { buildMainMessages } from "./mockData";
import { mockSearch } from "./mockSearch";

const NOW = new Date(2026, 11, 1, 18, 0).getTime();
const messages = buildMainMessages(NOW);
const subjects = (q: string, sort: "date_desc" | "relevance" = "date_desc") =>
  mockSearch(messages, q, 0, 200, sort, NOW).items.map((m) => m.subject);

describe("mockSearch", () => {
  it("requête vide → tous les messages, du plus récent au plus ancien", () => {
    const r = mockSearch(messages, "", 0, 200, "date_desc", NOW);
    expect(r.total).toBe(messages.length);
    const dates = r.items.map((m) => m.date ?? 0);
    expect([...dates].sort((x, y) => y - x)).toEqual(dates);
  });

  it("texte libre insensible aux accents et à la casse", () => {
    expect(subjects("REUNION")).toEqual(subjects("réunion"));
    expect(subjects("reunion").length).toBeGreaterThanOrEqual(3);
  });

  it("opérateurs from:, to:, subject:, has:attachment, label:, is:", () => {
    expect(subjects("from:julien").every((s) => s.length > 0)).toBe(true);
    expect(mockSearch(messages, "from:julien", 0, 200, "date_desc", NOW).items.every((m) =>
      m.from.some((f) => f.address?.startsWith("julien")),
    )).toBe(true);
    expect(subjects("to:michael")).toContain("Re: Q3 report — draft for review");
    expect(subjects("subject:facture")).toEqual(["Votre facture n° 2024-118 est disponible"]);
    expect(mockSearch(messages, "has:attachment", 0, 200, "date_desc", NOW).items.every((m) => m.has_attachment)).toBe(true);
    expect(subjects('label:"Catégorie: Promotions"')).toHaveLength(2);
    expect(mockSearch(messages, "is:unread", 0, 200, "date_desc", NOW).items.every((m) => m.labels.includes("Unread"))).toBe(true);
    expect(subjects("in:sent").every((s) => s.startsWith("Re:"))).toBe(true);
  });

  it("négation et phrases exactes", () => {
    const withAtt = subjects("has:attachment").length;
    const withoutPdf = subjects("has:attachment -filename:pdf").length;
    expect(withoutPdf).toBeLessThan(withAtt);
    expect(subjects('"inversés index"')).toEqual([]);
    expect(subjects('"index inversés"').length).toBeGreaterThan(0);
  });

  it("OR et opérateur inconnu (avertissement)", () => {
    expect(subjects("subject:annecy OR subject:noël").length).toBe(6);
    const r = mockSearch(messages, "foo:bar", 0, 10, "date_desc", NOW);
    expect(r.warnings.length).toBe(1);
  });

  it("pagination, highlight_terms et extrait avec <b>", () => {
    const p1 = mockSearch(messages, "", 0, 10, "date_desc", NOW);
    const p2 = mockSearch(messages, "", 10, 10, "date_desc", NOW);
    expect(p1.items).toHaveLength(10);
    expect(p2.items[0]?.id).not.toBe(p1.items[0]?.id);
    const r = mockSearch(messages, "tantivy", 0, 10, "relevance", NOW);
    expect(r.highlight_terms).toContain("tantivy");
    expect(r.items[0]?.subject).toMatch(/tantivy/);
    // l'extrait vient du corps : null si le terme n'apparaît que dans l'objet
    const withSnippet = r.items.filter((m) => m.snippet !== null);
    expect(withSnippet.length).toBeGreaterThan(0);
    expect(withSnippet.every((m) => /<b>tantivy<\/b>/i.test(m.snippet ?? ""))).toBe(true);
  });

  it("dates et tailles", () => {
    expect(mockSearch(messages, "newer_than:1d", 0, 200, "date_desc", NOW).items.every((m) => (m.date ?? 0) > NOW / 1000 - 86400)).toBe(true);
    expect(mockSearch(messages, "larger:2M", 0, 200, "date_desc", NOW).items.every((m) => m.size > 2 * 1024 * 1024)).toBe(true);
    expect(subjects("before:2000/01/01")).toEqual([]);
    // comme le parseur Rust : pas de décimales, condition ignorée avec un avertissement
    const decimal = mockSearch(messages, "larger:1.5M", 0, 200, "date_desc", NOW);
    expect(decimal.warnings.some((w) => w.includes("1.5M"))).toBe(true);
    expect(decimal.total).toBe(messages.length);
    expect(mockSearch(messages, "larger:1536K", 0, 200, "date_desc", NOW).items.every((m) => m.size > 1536 * 1024)).toBe(true);
    expect(mockSearch(messages, "smaller:10MB", 0, 200, "date_desc", NOW).warnings).toEqual([]);
  });
});
