import { describe, expect, it } from "vitest";
import { addTermToQuery, buildAdvancedQuery, emptyCriteria, labelTerm, pushHistory, quoteValue } from "./query";

describe("quoteValue", () => {
  it("quotes when needed", () => {
    expect(quoteValue("Inbox")).toBe("Inbox");
    expect(quoteValue("Category Promotions")).toBe('"Category Promotions"');
    expect(quoteValue("Projects:Atlas")).toBe('"Projects:Atlas"');
    expect(quoteValue('say "hello"')).toBe('"say hello"');
  });
});

describe("labelTerm / addTermToQuery", () => {
  it("adds a label without duplicates", () => {
    expect(labelTerm("Category Promotions")).toBe('label:"Category Promotions"');
    expect(addTermToQuery("", "label:Inbox")).toBe("label:Inbox");
    expect(addTermToQuery("invoice", "label:Inbox")).toBe("invoice label:Inbox");
    expect(addTermToQuery("invoice label:Inbox", "label:Inbox")).toBe("invoice label:Inbox");
  });
});

describe("buildAdvancedQuery", () => {
  it("generates a Gmail-style text query", () => {
    const q = buildAdvancedQuery({
      ...emptyCriteria(),
      from: "Liam Walker",
      to: "emma@gmail.com",
      subject: "résumé",
      hasWords: "atlas planning",
      notWords: 'draft "version 1"',
      hasAttachment: true,
      sizeOp: "larger",
      size: "2",
      sizeUnit: "M",
      after: "2024-03-01",
      before: "2024-04-15",
    });
    expect(q).toBe(
      'from:"Liam Walker" to:emma@gmail.com subject:résumé atlas planning -draft -"version 1" ' +
        "has:attachment larger:2M after:2024/03/01 before:2024/04/15",
    );
  });

  it("emits only integer sizes (the Rust parser refuses decimals)", () => {
    const size = (value: string, sizeUnit: "M" | "K" | "") => buildAdvancedQuery({ ...emptyCriteria(), size: value, sizeUnit });
    expect(size("1.5", "M")).toBe("larger:1536K");
    expect(size("1,5", "M")).toBe("larger:1536K");
    expect(size("0.5", "K")).toBe("larger:512");
    expect(size("1.3", "M")).toBe("larger:1363149");
    expect(size("2", "M")).toBe("larger:2M");
    expect(size("10", "")).toBe("larger:10");
    expect(size("0.2", "")).toBe("larger:1");
    for (const q of [size("1.5", "M"), size("1.3", "M"), size("0.5", "K")]) expect(q).toMatch(/^larger:\d+[KM]?$/);
  });

  it("ignores empty fields and invalid sizes", () => {
    expect(buildAdvancedQuery({ ...emptyCriteria(), size: "abc", subject: "  " })).toBe("");
  });
});

describe("pushHistory", () => {
  it("keeps the last 10 unique queries, most recent first", () => {
    let h: string[] = [];
    for (let i = 0; i < 12; i++) h = pushHistory(h, `q${i}`);
    expect(h).toHaveLength(10);
    expect(h[0]).toBe("q11");
    h = pushHistory(h, "q5");
    expect(h[0]).toBe("q5");
    expect(h.filter((x) => x === "q5")).toHaveLength(1);
    expect(pushHistory(h, "   ")).toBe(h);
  });
});
