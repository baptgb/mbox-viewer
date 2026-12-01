// Pièces jointes : quelles parties sont réellement affichées dans le corps, et nom de fichier sûr
// à proposer dans le dialogue « Enregistrer ».

import type { Attachment, InlineImage } from "../api/types";
import { normalizeCid } from "./sanitize";

export interface InlineContext {
  html_body: string | null;
  inline_images: readonly InlineImage[];
}

const CID_REF = /cid:([^"'\s)>]+)/gi;

function referencedCids(html: string | null): Set<string> {
  const out = new Set<string>();
  if (!html) return out;
  for (const m of html.matchAll(CID_REF)) if (m[1]) out.add(normalizeCid(m[1]));
  return out;
}

/**
 * Vrai seulement pour une image inline effectivement affichée dans le corps HTML via `cid:`
 * (présente dans `inline_images` et référencée par le HTML). Toute autre partie — PDF marqué
 * inline avec Content-ID (Apple Mail, factures en multipart/related), image trop grosse pour
 * `inline_images` ou non référencée — doit rester listée et téléchargeable.
 */
export function isDisplayedInline(a: Attachment, ctx: InlineContext, refs: Set<string> = referencedCids(ctx.html_body)): boolean {
  if (!a.is_inline || !a.content_id || !a.mime_type.toLowerCase().startsWith("image/")) return false;
  const cid = normalizeCid(a.content_id);
  return refs.has(cid) && ctx.inline_images.some((img) => normalizeCid(img.content_id) === cid);
}

/** Pièces jointes à lister dans le volet de lecture. */
export function visibleAttachments(detail: InlineContext & { attachments: readonly Attachment[] }): Attachment[] {
  const refs = referencedCids(detail.html_body);
  return detail.attachments.filter((a) => !isDisplayedInline(a, detail, refs));
}

const MAX_FILENAME_LENGTH = 200;
// Caractères interdits sous Windows, contrôles C0/C1 et contrôles bidi (nom « facture‮fdp.exe »).
const UNSAFE_CHARS = /[<>:"/\\|?*\u0000-\u001f\u007f-\u009f؜‎‏‪-‮⁦-⁩]/g;
const RESERVED = /^(con|prn|aux|nul|com\d|lpt\d)$/i;

function truncateKeepingExtension(name: string, max: number): string {
  const chars = Array.from(name);
  if (chars.length <= max) return name;
  const dot = name.lastIndexOf(".");
  const ext = dot > 0 ? Array.from(name.slice(dot)) : [];
  if (ext.length > 0 && ext.length < 16) return chars.slice(0, max - ext.length).join("") + ext.join("");
  return chars.slice(0, max).join("");
}

/**
 * Nom de base sûr pour le dialogue « Enregistrer » (même règles que `sanitize_filename` côté
 * Rust) : jamais de chemin ni de `..`, caractères interdits remplacés par `_`, noms réservés
 * Windows préfixés, longueur bornée. Le dialogue ne doit pas pouvoir être dirigé par l'email.
 */
export function safeFileName(name: string | null | undefined, fallback: string): string {
  const base = (name ?? "").split(/[\\/]/).pop() ?? "";
  const cleaned = base.replace(UNSAFE_CHARS, "_").replace(/^[.\s]+|[.\s]+$/g, "");
  let out = cleaned || fallback;
  out = truncateKeepingExtension(out, MAX_FILENAME_LENGTH);
  const stem = out.split(".")[0]?.trim() ?? "";
  if (RESERVED.test(stem)) out = `_${out}`;
  return out;
}

// Contrôles C0/C1 et contrôles bidi : un nom « facture\u202Efdp.exe » s'afficherait « facture exe.pdf ».
const DISPLAY_UNSAFE = /[\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;

/** Nom de pièce jointe à afficher : caractères de contrôle et de direction remplacés par « _ ». */
export function displayFileName(name: string | null | undefined): string {
  return (name ?? "").replace(DISPLAY_UNSAFE, "_").trim();
}
