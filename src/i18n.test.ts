import { afterEach, describe, expect, it } from "vitest";
import { MESSAGES, detectLang, getLang, setLang, t, tn } from "./i18n";

describe("i18n", () => {
  afterEach(() => setLang("en"));

  it("detects the system language", () => {
    expect(detectLang("fr-CA")).toBe("fr");
    expect(detectLang("en-GB")).toBe("en");
    expect(detectLang("de-DE")).toBe("en");
    expect(detectLang(undefined)).toBe("en");
  });

  it("translates and interpolates", () => {
    setLang("fr");
    expect(getLang()).toBe("fr");
    expect(t("toast.unsupported", { name: "notes.txt" })).toBe("notes.txt n'est pas un fichier .mbox");
    setLang("en");
    expect(t("toast.unsupported", { name: "notes.txt" })).toBe("notes.txt is not an .mbox file");
  });

  it("handles plurals", () => {
    setLang("fr");
    expect(tn("list.results", 0)).toBe("0 résultat");
    expect(tn("list.results", 1)).toBe("1 résultat");
    expect(tn("list.results", 1234)).toBe("1 234 résultats");
    setLang("en");
    expect(tn("list.results", 1)).toBe("1 result");
    expect(tn("list.results", 2)).toBe("2 results");
  });

  it("fr and en define exactly the same keys", () => {
    expect(Object.keys(MESSAGES.en).sort()).toEqual(Object.keys(MESSAGES.fr).sort());
    for (const v of Object.values(MESSAGES.en)) expect(v.trim()).not.toBe("");
  });
});
