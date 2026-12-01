import { describe, expect, it } from "vitest";
import { decodeEntities, highlightText, parseSnippet } from "./highlight";

describe("parseSnippet", () => {
  it("découpe sur <b> et décode les entités", () => {
    expect(parseSnippet("la <b>réunion</b> &amp; le &lt;plan&gt;")).toEqual([
      { text: "la ", hit: false },
      { text: "réunion", hit: true },
      { text: " & le <plan>", hit: false },
    ]);
  });

  it("ne produit jamais de balise HTML active", () => {
    const segs = parseSnippet("&lt;script&gt;alert(1)&lt;/script&gt; <i>x</i>");
    expect(segs.map((s) => s.text).join("")).toBe("<script>alert(1)</script> <i>x</i>");
    expect(segs.every((s) => !s.hit)).toBe(true);
  });

  it("tolère une balise non fermée", () => {
    expect(parseSnippet("a <b>b")).toEqual([
      { text: "a ", hit: false },
      { text: "b", hit: true },
    ]);
  });
});

describe("decodeEntities", () => {
  it("décode les entités numériques", () => {
    expect(decodeEntities("&#233;t&#xE9; &#39;x&#39; &quot;")).toBe("été 'x' \"");
  });
});

describe("highlightText", () => {
  it("surligne sans tenir compte des accents ni de la casse", () => {
    expect(highlightText("Compte rendu de la Réunion", ["reunion"])).toEqual([
      { text: "Compte rendu de la ", hit: false },
      { text: "Réunion", hit: true },
    ]);
  });

  it("ne surligne qu'en début de mot et fusionne les chevauchements", () => {
    const segs = highlightText("planning plan", ["plan", "planning"]);
    expect(segs).toEqual([
      { text: "planning", hit: true },
      { text: " ", hit: false },
      { text: "plan", hit: true },
    ]);
    expect(highlightText("explanation", ["plan"])).toEqual([{ text: "explanation", hit: false }]);
  });

  it("retourne le texte brut sans termes", () => {
    expect(highlightText("abc", [])).toEqual([{ text: "abc", hit: false }]);
  });
});
