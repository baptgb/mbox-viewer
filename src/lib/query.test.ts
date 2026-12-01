import { describe, expect, it } from "vitest";
import { addTermToQuery, buildAdvancedQuery, emptyCriteria, labelTerm, pushHistory, quoteValue } from "./query";

describe("quoteValue", () => {
  it("met entre guillemets si nécessaire", () => {
    expect(quoteValue("Inbox")).toBe("Inbox");
    expect(quoteValue("Catégorie: Promotions")).toBe('"Catégorie: Promotions"');
    expect(quoteValue('dit "bonjour"')).toBe('"dit bonjour"');
  });
});

describe("labelTerm / addTermToQuery", () => {
  it("ajoute un label sans doublon", () => {
    expect(labelTerm("Catégorie: Promotions")).toBe('label:"Catégorie: Promotions"');
    expect(addTermToQuery("", "label:Inbox")).toBe("label:Inbox");
    expect(addTermToQuery("facture", "label:Inbox")).toBe("facture label:Inbox");
    expect(addTermToQuery("facture label:Inbox", "label:Inbox")).toBe("facture label:Inbox");
  });
});

describe("buildAdvancedQuery", () => {
  it("génère une requête texte façon Gmail", () => {
    const q = buildAdvancedQuery({
      ...emptyCriteria(),
      from: "Julien Moreau",
      to: "camille@gmail.com",
      subject: "réunion",
      hasWords: "atlas planning",
      notWords: 'brouillon "version 1"',
      hasAttachment: true,
      sizeOp: "larger",
      size: "2",
      sizeUnit: "M",
      after: "2024-03-01",
      before: "2024-04-15",
    });
    expect(q).toBe(
      'from:"Julien Moreau" to:camille@gmail.com subject:réunion atlas planning -brouillon -"version 1" ' +
        "has:attachment larger:2M after:2024/03/01 before:2024/04/15",
    );
  });

  it("n'émet que des tailles entières (le parseur Rust refuse les décimales)", () => {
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

  it("ignore les champs vides et les tailles invalides", () => {
    expect(buildAdvancedQuery({ ...emptyCriteria(), size: "abc", subject: "  " })).toBe("");
  });
});

describe("pushHistory", () => {
  it("garde les 10 dernières requêtes uniques, la plus récente en tête", () => {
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
