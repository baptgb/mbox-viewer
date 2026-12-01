import { describe, expect, it } from "vitest";
import { chipLabels, isHiddenLabel, sidebarLabels, systemLabel } from "./labels";

describe("labels système (miroir de query/parser.rs)", () => {
  it("reconnaît les alias français et anglais, casse et accents ignorés", () => {
    const cases: Array<[string, string]> = [
      ["Envoyés", "sent"],
      ["Messages envoyés", "sent"],
      ["Sent", "sent"],
      ["Non lus", "unread"],
      ["Brouillons", "drafts"],
      ["Draft", "drafts"],
      ["Suivis", "starred"],
      ["Corbeille", "trash"],
      ["Boîte de réception", "inbox"],
      ["BOITE DE RECEPTION", "inbox"],
      ["Spam", "spam"],
      ["Important", "important"],
    ];
    for (const [label, expected] of cases) expect(systemLabel(label), label).toBe(expected);
    expect(systemLabel("Factures")).toBeNull();
  });

  it("masque le label technique Opened dans les puces et la barre latérale", () => {
    expect(isHiddenLabel("Opened")).toBe(true);
    expect(chipLabels(["Opened", "Factures", "Envoyés"])).toEqual(["Factures"]);
    const shown = sidebarLabels([
      { label: "Opened", count: 30 },
      { label: "Factures", count: 5 },
      { label: "Inbox", count: 40 },
    ]).map((l) => l.label);
    expect(shown).toEqual(["Inbox", "Factures"]);
  });
});
