import { describe, expect, it } from "vitest";
import { fold, foldWithMap } from "./fold";

describe("fold", () => {
  it("retire accents et casse", () => {
    expect(fold("Réunion ÉTÉ")).toBe("reunion ete");
    expect(fold("Œuvre Straße")).toBe("oeuvre strasse");
  });

  it("garde la correspondance des index vers la chaîne d'origine", () => {
    const { folded, map } = foldWithMap("Ça œuvre");
    expect(folded).toBe("ca oeuvre");
    // « o » et « e » de « oe » pointent tous deux vers « œ » (index 3)
    expect(map[3]).toBe(3);
    expect(map[4]).toBe(3);
    expect(map[folded.length]).toBe("Ça œuvre".length);
  });
});
