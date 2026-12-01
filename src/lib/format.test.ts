import { describe, expect, it } from "vitest";
import { formatAddress, formatAddressList, formatListDate, formatSize } from "./format";

const at = (y: number, m: number, d: number, h = 0, min = 0) => new Date(y, m - 1, d, h, min).getTime() / 1000;

describe("formatListDate", () => {
  const now = new Date(2026, 11, 1, 18, 0);

  it("affiche l'heure pour aujourd'hui", () => {
    expect(formatListDate(at(2026, 12, 1, 9, 5), now, "fr")).toBe("09:05");
  });

  it("affiche jour + mois pour cette année", () => {
    expect(formatListDate(at(2026, 3, 12, 10), now, "fr")).toBe("12 mars");
    expect(formatListDate(at(2026, 3, 12, 10), now, "en")).toBe("Mar 12");
  });

  it("affiche la date complète pour les années précédentes", () => {
    expect(formatListDate(at(2024, 3, 12, 10), now, "fr")).toBe("12/03/2024");
  });

  it("gère une date inconnue", () => {
    expect(formatListDate(null, now, "fr")).toBe("");
  });
});

describe("formatSize", () => {
  it("utilise les unités localisées", () => {
    expect(formatSize(512, "fr")).toBe("512 o");
    expect(formatSize(1536, "fr")).toBe("1,5 Ko");
    expect(formatSize(25 * 1024 * 1024, "fr")).toBe("25 Mo");
    expect(formatSize(1536, "en")).toBe("1.5 KB");
    expect(formatSize(-3, "en")).toBe("0 B");
  });
});

describe("formatAddress", () => {
  it("préfère le nom, sinon l'adresse", () => {
    expect(formatAddress({ name: "Léa", address: "lea@x.fr" })).toBe("Léa");
    expect(formatAddress({ name: null, address: "lea@x.fr" })).toBe("lea@x.fr");
    expect(formatAddress({ name: "  ", address: null })).toBe("");
    expect(formatAddressList([{ name: "A", address: "a@x" }, { name: null, address: "b@x" }], true)).toBe(
      "A <a@x>, b@x",
    );
  });
});
