import { describe, expect, it } from "vitest";
import type { Attachment, InlineImage } from "../api/types";
import { displayFileName, isDisplayedInline, safeFileName, visibleAttachments } from "./attachments";

const att = (over: Partial<Attachment>): Attachment => ({
  index: 0,
  filename: "x",
  mime_type: "application/octet-stream",
  size: 10,
  content_id: null,
  is_inline: false,
  ...over,
});

const LOGO: InlineImage = { content_id: "<logo@example.com>", mime_type: "image/png", data_url: "data:image/png;base64,AA==" };

describe("isDisplayedInline / visibleAttachments", () => {
  const logo = att({ index: 0, filename: "logo.png", mime_type: "image/png", content_id: "logo@example.com", is_inline: true });
  const invoice = att({ index: 1, filename: "facture.pdf", mime_type: "application/pdf", content_id: "facture@example.com", is_inline: true });
  const orphan = att({ index: 2, filename: "photo.jpg", mime_type: "image/jpeg", content_id: "photo@example.com", is_inline: true });
  const html = '<p>Bonjour</p><img src="cid:logo@example.com">';

  it("masque seulement les images affichées dans le corps via cid:", () => {
    const detail = { html_body: html, inline_images: [LOGO], attachments: [logo, invoice, orphan] };
    expect(isDisplayedInline(logo, detail)).toBe(true);
    expect(isDisplayedInline(invoice, detail)).toBe(false);
    expect(isDisplayedInline(orphan, detail)).toBe(false);
    expect(visibleAttachments(detail).map((a) => a.filename)).toEqual(["facture.pdf", "photo.jpg"]);
  });

  it("une image inline absente de inline_images (trop grosse) ou non référencée reste téléchargeable", () => {
    expect(isDisplayedInline(logo, { html_body: html, inline_images: [] })).toBe(false);
    expect(isDisplayedInline(logo, { html_body: "<p>sans image</p>", inline_images: [LOGO] })).toBe(false);
    expect(isDisplayedInline(logo, { html_body: null, inline_images: [LOGO] })).toBe(false);
  });

  it("compare les Content-ID sans casse, chevrons ni encodage %", () => {
    const detail = { html_body: '<img src="CID:Logo%40Example.com">', inline_images: [LOGO] };
    expect(isDisplayedInline({ ...logo, content_id: "<LOGO@example.com>" }, detail)).toBe(true);
  });
});

describe("safeFileName", () => {
  it("ne garde que le nom de base, sans chemin ni ..", () => {
    expect(safeFileName("/Users/Shared/../../Applications/Utilities/x.command", "f")).toBe("x.command");
    expect(safeFileName("..\\..\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Startup\\maj.bat", "f")).toBe("maj.bat");
    expect(safeFileName("C:\\Documents and Settings\\x\\devis.doc", "f")).toBe("devis.doc");
    expect(safeFileName("..", "piece.pdf")).toBe("piece.pdf");
    expect(safeFileName(null, "piece.pdf")).toBe("piece.pdf");
    expect(safeFileName("   ", "piece.pdf")).toBe("piece.pdf");
  });

  it("remplace les caractères interdits, de contrôle et bidi", () => {
    expect(safeFileName("RE: Projet?.eml", "f")).toBe("RE_ Projet_.eml");
    expect(safeFileName("a:b.pdf", "f")).toBe("a_b.pdf");
    expect(safeFileName("a\u0000b\nc|d*e\"f<g>h.txt", "f")).toBe("a_b_c_d_e_f_g_h.txt");
    expect(safeFileName("facture\u202Efdp.exe", "f")).toBe("facture_fdp.exe");
    expect(safeFileName("  rapport.pdf. ", "f")).toBe("rapport.pdf");
  });

  it("préfixe les noms réservés Windows et borne la longueur en gardant l'extension", () => {
    expect(safeFileName("CON.txt", "f")).toBe("_CON.txt");
    expect(safeFileName("com1", "f")).toBe("_com1");
    const long = safeFileName(`${"é".repeat(300)}.pdf`, "f");
    expect(long.length).toBeLessThanOrEqual(200);
    expect(long.endsWith(".pdf")).toBe(true);
  });
});

describe("displayFileName", () => {
  it("remplace les caractères de contrôle et de direction (bidi)", () => {
    expect(displayFileName("facture‮fdp.exe")).toBe("facture_fdp.exe");
    expect(displayFileName("a\u0000b‏c⁦d")).toBe("a_b_c_d");
    expect(displayFileName("  Rapport été.pdf ")).toBe("Rapport été.pdf");
    expect(displayFileName(null)).toBe("");
  });
});
