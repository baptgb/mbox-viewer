import { describe, expect, it } from "vitest";
import type { AnnotationsView } from "../api/types";
import { activeFolderId, folderTerm, mailtoAddress, renameTermInQuery, removeTermFromQuery, tagTerm, tagState } from "./annotations";

const view: AnnotationsView = {
  mailbox_id: "m",
  tags: [{ id: "t1", name: "À traiter", color: 1, count: 2 }],
  folders: [
    { id: "f1", name: "Voyages", query: "annecy", count: 4, created_at: 0 },
    { id: "f2", name: "Factures 2026", query: null, count: 0, created_at: 0 },
  ],
};

describe("annotations (requêtes)", () => {
  it("construit des termes tag:/folder: toujours entre guillemets", () => {
    expect(tagTerm("À traiter")).toBe('tag:"À traiter"');
    expect(folderTerm("Voyages")).toBe('folder:"Voyages"');
    expect(folderTerm('Dit "x"')).toBe('folder:"Dit x"');
  });

  it("reconnaît le dossier de la requête courante (casse ignorée, guillemets facultatifs)", () => {
    expect(activeFolderId('folder:"voyages"', view)).toBe("f1");
    expect(activeFolderId("folder:Voyages has:attachment", view)).toBe("f1");
    expect(activeFolderId('folder:"Factures 2026"', view)).toBe("f2");
    expect(activeFolderId("-folder:Voyages", view)).toBeNull();
    expect(activeFolderId("annecy", view)).toBeNull();
    expect(activeFolderId('folder:"Inconnu"', view)).toBeNull();
  });

  it("renomme ou retire un terme dans la requête", () => {
    expect(renameTermInQuery('folder:"Voyages" annecy', "folder", "Voyages", "Vacances")).toBe('folder:"Vacances" annecy');
    expect(renameTermInQuery("tag:atlas", "tag", "Atlas", "Client Atlas")).toBe('tag:"Client Atlas"');
    expect(renameTermInQuery("annecy", "tag", "Atlas", "X")).toBeNull();
    expect(removeTermFromQuery('annecy -tag:"À traiter"', "tag", "à traiter")).toBe("annecy");
  });

  it("état des cases à cocher d'un tag pour une sélection", () => {
    const msgs = [
      { id: 1, tag_ids: ["t1"] },
      { id: 2, tag_ids: [] },
    ];
    expect(tagState("t1", [1], msgs)).toBe(true);
    expect(tagState("t1", [1, 2], msgs)).toBe("mixed");
    expect(tagState("t1", [2], msgs)).toBe(false);
  });

  it("extrait l'adresse d'un lien mailto:", () => {
    expect(mailtoAddress("mailto:lea%40ex.fr?subject=Bonjour")).toBe("lea@ex.fr");
    expect(mailtoAddress("MAILTO:a@b.c")).toBe("a@b.c");
    expect(mailtoAddress("https://x.fr")).toBeNull();
    expect(mailtoAddress("mailto:")).toBeNull();
    expect(mailtoAddress("mailto:%E0%A4%A")).toBe("%E0%A4%A");
  });
});
