import { beforeEach, describe, expect, it } from "vitest";
import { mockApi, resetMock } from "./mock";
import { buildMainMessages } from "./mockData";
import { MockAnnotations, renameAnnotationTerm } from "./mockAnnotations";
import { mockSearch } from "./mockSearch";

async function mainId(): Promise<string> {
  const [mb] = await mockApi.listMailboxes();
  if (!mb) throw new Error("mailbox attendue");
  return mb.id;
}

describe("mock — annotations", () => {
  beforeEach(() => resetMock());

  it("pré-remplit deux tags et un dossier, triés par nom, avec compteurs", async () => {
    const id = await mainId();
    const v = await mockApi.getAnnotations(id);
    expect(v.mailbox_id).toBe(id);
    // tri du backend : nom en minuscules, ordre des points de code (l'interface re-trie selon la langue)
    expect(v.tags.map((t) => t.name)).toEqual(["Client Atlas", "À traiter"]);
    expect(v.tags.every((t) => t.count > 0 && t.color >= 0 && t.color < 16)).toBe(true);
    expect(v.folders).toHaveLength(1);
    expect(v.folders[0]).toMatchObject({ name: "Voyages", query: "subject:annecy", count: 4 });
  });

  it("mailbox inconnue → mailbox_not_found", async () => {
    await expect(mockApi.getAnnotations("nope")).rejects.toMatchObject({ kind: "mailbox_not_found" });
  });

  it("createTag valide le nom (vide, trop long, doublon insensible à la casse) et la couleur", async () => {
    const id = await mainId();
    await expect(mockApi.createTag(id, "   ", 0)).rejects.toMatchObject({ kind: "other" });
    await expect(mockApi.createTag(id, "x".repeat(61), 0)).rejects.toMatchObject({ kind: "other" });
    await expect(mockApi.createTag(id, "client atlas", 0)).rejects.toMatchObject({ kind: "other", message: expect.stringContaining("existe déjà") });
    await expect(mockApi.createTag(id, "Ok", 16)).rejects.toMatchObject({ kind: "other" });
    await expect(mockApi.createTag(id, "Ok", 1.5)).rejects.toMatchObject({ kind: "other" });
    const v = await mockApi.createTag(id, "  Urgent ", 0);
    expect(v.tags.find((t) => t.name === "Urgent")).toMatchObject({ color: 0, count: 0 });
    expect(v.tags.map((t) => t.name)).toEqual(["Client Atlas", "Urgent", "À traiter"]);
    await expect(mockApi.createTag(id, 'Dit "oui"', 0)).rejects.toMatchObject({ message: "Le nom ne peut pas contenir de guillemets" });
    await expect(mockApi.createFolder(id, "« Archives »", null)).rejects.toMatchObject({ kind: "other" });
    await expect(mockApi.createTag(id, "a\u0007b", 0)).rejects.toMatchObject({ message: "Le nom ne peut pas contenir de caractère de contrôle" });
    // ordre du Rust : nom, puis couleur, puis unicité
    await expect(mockApi.createTag(id, "client atlas", 99)).rejects.toMatchObject({ message: "Couleur invalide : 99 (attendu : 0 à 15)" });
    // 60 caractères exactement : accepté
    await expect(mockApi.createTag(id, "é".repeat(60), 2)).resolves.toBeTruthy();
  });

  it("updateTag : champs absents inchangés ; renommer en changeant la casse est permis", async () => {
    const id = await mainId();
    const tag = (await mockApi.getAnnotations(id)).tags.find((t) => t.name === "Client Atlas");
    if (!tag) throw new Error("tag attendu");
    let v = await mockApi.updateTag(id, tag.id, { color: 3 });
    expect(v.tags.find((t) => t.id === tag.id)).toMatchObject({ name: tag.name, color: 3 });
    v = await mockApi.updateTag(id, tag.id, { name: tag.name.toUpperCase() });
    expect(v.tags.find((t) => t.id === tag.id)?.name).toBe(tag.name.toUpperCase());
    await expect(mockApi.updateTag(id, tag.id, { name: "À TRAITER" })).rejects.toMatchObject({ kind: "other" });
    await expect(mockApi.updateTag(id, "t_absent", { color: 1 })).rejects.toMatchObject({ kind: "other" });
  });

  it("setMessageTags : ajoute/retire, ignore les ids inconnus, tag inconnu → erreur", async () => {
    const id = await mainId();
    const v0 = await mockApi.createTag(id, "Lu", 4);
    const tagId = v0.tags.find((t) => t.name === "Lu")?.id ?? "";
    let v = await mockApi.setMessageTags(id, [0, 1, 99999, -1], [tagId], []);
    expect(v.tags.find((t) => t.id === tagId)?.count).toBe(2);
    const detail = await mockApi.getMessage(id, 1);
    expect(detail.summary.tag_ids).toContain(tagId);
    v = await mockApi.setMessageTags(id, [1], [], [tagId]);
    expect(v.tags.find((t) => t.id === tagId)?.count).toBe(1);
    await expect(mockApi.setMessageTags(id, [0], ["t_absent"], [])).rejects.toMatchObject({ kind: "other" });
  });

  it("deleteTag retire le tag de tous les messages", async () => {
    const id = await mainId();
    const tag = (await mockApi.getAnnotations(id)).tags[0];
    if (!tag) throw new Error("tag attendu");
    const v = await mockApi.deleteTag(id, tag.id);
    expect(v.tags.some((t) => t.id === tag.id)).toBe(false);
    const r = await mockApi.search(id, "", 0, 200);
    expect(r.items.some((m) => m.tag_ids.includes(tag.id))).toBe(false);
  });

  it("dossiers : créer, ajouter (idempotent), retirer, renommer, supprimer", async () => {
    const id = await mainId();
    let v = await mockApi.createFolder(id, "Archives", null);
    const folder = v.folders.find((f) => f.name === "Archives");
    expect(folder).toMatchObject({ query: null, count: 0 });
    const fid = folder?.id ?? "";
    v = await mockApi.addToFolder(id, fid, [2, 3, 3]);
    v = await mockApi.addToFolder(id, fid, [2]);
    expect(v.folders.find((f) => f.id === fid)?.count).toBe(2);
    v = await mockApi.removeFromFolder(id, fid, [3, 3]);
    expect(v.folders.find((f) => f.id === fid)?.count).toBe(1);
    await expect(mockApi.renameFolder(id, fid, "voyages")).rejects.toMatchObject({ kind: "other" });
    v = await mockApi.renameFolder(id, fid, "Classés");
    expect(v.folders.map((f) => f.name)).toEqual(["Classés", "Voyages"]);
    v = await mockApi.deleteFolder(id, fid);
    expect(v.folders.map((f) => f.name)).toEqual(["Voyages"]);
    expect((await mockApi.getMessage(id, 2)).summary.folder_ids).toEqual([]);
    await expect(mockApi.addToFolder(id, "f_absent", [0])).rejects.toMatchObject({ kind: "other" });
  });

  it("addSearchToFolder ajoute TOUS les résultats (au-delà d'une page)", async () => {
    const id = await mainId();
    let v = await mockApi.createFolder(id, "Tout", "");
    const fid = v.folders.find((f) => f.name === "Tout")?.id ?? "";
    v = await mockApi.addSearchToFolder(id, fid, "");
    expect(v.folders.find((f) => f.id === fid)?.count).toBe(45);
    // requête vide ou blanche → null (comme le Rust)
    expect(v.folders.find((f) => f.id === fid)?.query).toBeNull();
    const r = await mockApi.search(id, 'folder:"tout"', 0, 10);
    expect(r.total).toBe(45);
    expect(r.items.every((m) => m.folder_ids.includes(fid))).toBe(true);
  });

  it("createFolder : requête nettoyée ; plafond réservé à addSearchToFolder (message du Rust)", async () => {
    const ann = new MockAnnotations(() => 600_000);
    const fid = ann.createFolder("Gros", "  from:a  ");
    expect(ann.view("x").folders[0]?.query).toBe("from:a");
    expect(() => ann.addSearchResults(fid, Array.from({ length: 500_001 }, (_, i) => i))).toThrow(
      expect.objectContaining({ kind: "other", message: "Trop de résultats (500 001) pour un dossier (max 500 000)" }),
    );
    expect(ann.view("x").folders[0]?.count).toBe(0);
    ann.addToFolder(fid, Array.from({ length: 500_001 }, (_, i) => i));
    expect(ann.view("x").folders[0]?.count).toBe(500_001);
  });

  it("tri par nom (minuscules, points de code) puis par id, comme le Rust", () => {
    const ann = new MockAnnotations(() => 1);
    ann.createTag("b", 0);
    ann.createTag("\u{1F600}", 0);
    ann.createTag("\uFF5E", 0);
    ann.createTag("A", 0);
    expect(ann.view("x").tags.map((t) => t.name)).toEqual(["A", "b", "\uFF5E", "\u{1F600}"]);
  });

  it("mailbox non prête : CRUD possible, assignations refusées (erreur index)", async () => {
    const [path] = await mockApi.pickMboxFiles();
    const info = await mockApi.openMailbox(path ?? "");
    expect(info.status).toBe("indexing");
    const v = await mockApi.createTag(info.id, "Brouillon", 3);
    const tag = v.tags.find((x) => x.name === "Brouillon")?.id ?? "";
    await expect(mockApi.setMessageTags(info.id, [0], [tag], [])).rejects.toMatchObject({ kind: "index" });
    const f = await mockApi.createFolder(info.id, "Plus tard", null);
    const fid = f.folders[0]?.id ?? "";
    await expect(mockApi.addToFolder(info.id, fid, [0])).rejects.toMatchObject({ kind: "index" });
    await expect(mockApi.addSearchToFolder(info.id, fid, "")).rejects.toMatchObject({ kind: "index" });
  });

  it("annotations propres à chaque mailbox et supprimées avec elle", async () => {
    const id = await mainId();
    await mockApi.createTag(id, "Perso", 5);
    await mockApi.removeMailbox(id);
    await expect(mockApi.getAnnotations(id)).rejects.toMatchObject({ kind: "mailbox_not_found" });
  });
});

describe("mockSearch — tag: / folder:", () => {
  const NOW = new Date(2026, 11, 1, 18, 0).getTime();
  const messages = buildMainMessages(NOW);
  const ann = new MockAnnotations(() => messages.length);
  const urgent = ann.createTag("Urgent", 0);
  const perso = ann.createTag("Perso famille", 5);
  const folder = ann.createFolder("Classés", null);
  ann.setMessageTags([0, 1, 2], [urgent], []);
  ann.setMessageTags([2, 3], [perso], []);
  ann.addToFolder(folder, [1, 2, 4]);
  const ids = (q: string) =>
    mockSearch(messages, q, 0, 200, "date_asc", NOW, ann)
      .items.map((m) => m.id)
      .sort((a, b) => a - b);

  it("casse ignorée, mot ou phrase", () => {
    expect(ids("tag:urgent")).toEqual([0, 1, 2]);
    expect(ids('tag:"PERSO FAMILLE"')).toEqual([2, 3]);
    expect(ids('folder:"classés"')).toEqual([1, 2, 4]);
  });

  it("négation et combinaison", () => {
    expect(ids("tag:urgent -tag:\"perso famille\"")).toEqual([0, 1]);
    expect(ids("tag:urgent folder:classés")).toEqual([1, 2]);
    expect(ids("tag:urgent OR folder:classés")).toEqual([0, 1, 2, 4]);
    expect(ids("-folder:classés").length).toBe(messages.length - 3);
  });

  it("nom inconnu → aucun résultat et avertissement ; pas de surlignage du nom", () => {
    const r = mockSearch(messages, "tag:inexistant", 0, 10, "date_desc", NOW, ann);
    expect(r.total).toBe(0);
    // même texte que `AnnotationStore::resolve_query` (Rust), sans doublon
    expect(r.warnings).toEqual(['Tag inconnu : "inexistant"']);
    const f = mockSearch(messages, "folder:zz OR folder:zz", 0, 10, "date_desc", NOW, ann);
    expect(f.warnings).toEqual(['Dossier inconnu : "zz"']);
    expect(mockSearch(messages, "tag:urgent", 0, 10, "date_desc", NOW, ann).highlight_terms).toEqual([]);
  });

  it("résumés décorés avec tag_ids et folder_ids", () => {
    const r = mockSearch(messages, "folder:classés", 0, 10, "date_asc", NOW, ann);
    const m2 = r.items.find((m) => m.id === 2);
    expect(m2?.tag_ids.sort()).toEqual([urgent, perso].sort());
    expect(m2?.folder_ids).toEqual([folder]);
  });

  it("in:/is: reconnaissent les libellés français (miroir du parseur Rust)", () => {
    const fr = buildMainMessages(NOW).map((m) => ({
      ...m,
      summary: { ...m.summary, labels: m.summary.labels.map((l) => (l === "Sent" ? "Envoyés" : l === "Unread" ? "Non lus" : l)) },
    }));
    const sent = mockSearch(fr, "in:sent", 0, 200, "date_desc", NOW);
    expect(sent.total).toBeGreaterThan(0);
    expect(sent.items.every((m) => m.labels.includes("Envoyés"))).toBe(true);
    expect(mockSearch(fr, "is:unread", 0, 200, "date_desc", NOW).total).toBeGreaterThan(0);
  });
});

describe("renommage : requêtes mémorisées des dossiers (miroir de query::rename_annotation_term)", () => {
  beforeEach(() => resetMock());

  it("mêmes cas que le test Rust renaming_annotation_terms_rewrites_only_matching_operator_values", () => {
    const r = renameAnnotationTerm;
    expect(r("-tag:Traité from:x", "tag", "traité", "Fait")).toBe('-tag:"Fait" from:x');
    expect(r('(TAG:"traité " OR folder:Traité) subject:"tag:Traité"', "tag", "Traité", "À voir")).toBe(
      '(TAG:"À voir" OR folder:Traité) subject:"tag:Traité"',
    );
    expect(r("(tag:Traité)|tag:«Traité» tag:“Traité”", "tag", "Traité", "Fait")).toBe('(tag:"Fait")|tag:"Fait" tag:"Fait"');
    expect(r('from:a tag:"Traité', "tag", "Traité", "Fait")).toBe('from:a tag:"Fait"');
    expect(r("folder:Docs tag:Docs", "folder", "docs", "Documents 2026")).toBe('folder:"Documents 2026" tag:Docs');
    for (const untouched of ["tag:Traitement", "from:tag:Traité", "foo:tag:Traité", '"tag:Traité"', "tag: Traité", "tag:", ""]) {
      expect(r(untouched, "tag", "Traité", "Fait"), untouched).toBeNull();
    }
    expect(r("--tag:Traité", "tag", "Traité", "Fait")).toBe('--tag:"Fait"');
  });

  it("renommer un tag réécrit tag: et -tag: dans les requêtes des dossiers ; les autres restent inchangées", async () => {
    const id = await mainId();
    let v = await mockApi.createFolder(id, "Suivi", '(tag:"client atlas" OR -TAG:Client) from:x');
    v = await mockApi.createFolder(id, "Négatif", "-tag:client");
    v = await mockApi.createFolder(id, "Autre", "tag:Clients folder:Client");
    const tag = v.tags.find((t) => t.name === "Client Atlas");
    if (!tag) throw new Error("tag attendu");
    v = await mockApi.updateTag(id, tag.id, { name: "Client" });
    v = await mockApi.updateTag(id, tag.id, { name: "  Nouveau  " });
    const q = (name: string) => v.folders.find((f) => f.name === name)?.query;
    expect(q("Suivi")).toBe('(tag:"Nouveau" OR -TAG:"Nouveau") from:x');
    expect(q("Négatif")).toBe('-tag:"Nouveau"');
    expect(q("Autre")).toBe("tag:Clients folder:Client");
    expect(q("Voyages")).toBe("subject:annecy");
    // couleur seule : rien n'est réécrit
    v = await mockApi.updateTag(id, tag.id, { color: 2 });
    expect(q("Suivi")).toBe('(tag:"Nouveau" OR -TAG:"Nouveau") from:x');
  });

  it("renommer un dossier réécrit folder: (y compris dans sa propre requête), pas tag:", async () => {
    const id = await mainId();
    let v = await mockApi.createFolder(id, "Combo", "folder:voyages -folder:\u201cVoyages\u201d tag:Voyages");
    const voyages = v.folders.find((f) => f.name === "Voyages");
    if (!voyages) throw new Error("dossier attendu");
    v = await mockApi.renameFolder(id, voyages.id, "Vacances");
    expect(v.folders.find((f) => f.name === "Combo")?.query).toBe('folder:"Vacances" -folder:"Vacances" tag:Voyages');
    const combo = v.folders.find((f) => f.name === "Combo");
    if (!combo) throw new Error("dossier attendu");
    v = await mockApi.renameFolder(id, combo.id, "Combo 2");
    expect(v.folders.find((f) => f.name === "Combo 2")?.query).toBe('folder:"Vacances" -folder:"Vacances" tag:Voyages');
  });

  it("renommage refusé (doublon) : requêtes inchangées", async () => {
    const id = await mainId();
    let v = await mockApi.createFolder(id, "Suivi", "tag:client atlas");
    const tag = v.tags.find((t) => t.name === "Client Atlas");
    if (!tag) throw new Error("tag attendu");
    await expect(mockApi.updateTag(id, tag.id, { name: "à traiter" })).rejects.toMatchObject({ kind: "other" });
    v = await mockApi.getAnnotations(id);
    expect(v.folders.find((f) => f.name === "Suivi")?.query).toBe("tag:client atlas");
  });
});
