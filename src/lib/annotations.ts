// Couche d'annotations côté interface : termes de requête `tag:` / `folder:`, état des cases à
// cocher d'un tag pour une sélection, adresse d'un lien `mailto:`.

import { TAG_COLORS, type AnnotationsView } from "../api/types";
import { splitTerms } from "./query";

export type AnnotationKind = "tag" | "folder";

/** Clé de comparaison d'un nom (casse ignorée, comme le backend). */
export function nameKey(name: string): string {
  return name.trim().toLowerCase();
}

function cleanName(name: string): string {
  return name.replace(/"/g, "").trim();
}

/** `tag:"Nom"` (toujours entre guillemets : le nom peut contenir des espaces ou des `:`). */
export function tagTerm(name: string): string {
  return `tag:"${cleanName(name)}"`;
}

export function folderTerm(name: string): string {
  return `folder:"${cleanName(name)}"`;
}

function termFor(kind: AnnotationKind, name: string): string {
  return kind === "tag" ? tagTerm(name) : folderTerm(name);
}

interface ParsedTerm {
  negated: boolean;
  kind: AnnotationKind;
  name: string;
}

const TERM_RE = /^(-?)(tag|folder):(?:"([^"]*)"?|([^"\s]+))$/i;

function parseTerm(term: string): ParsedTerm | null {
  const m = TERM_RE.exec(term);
  if (!m) return null;
  return {
    negated: m[1] === "-",
    kind: (m[2] ?? "").toLowerCase() as AnnotationKind,
    name: (m[3] ?? m[4] ?? "").trim(),
  };
}

/** Dossier désigné par un terme `folder:` positif de la requête (pour « Retirer du dossier »). */
export function activeFolderId(query: string, view: AnnotationsView | null): string | null {
  if (!view) return null;
  for (const term of splitTerms(query)) {
    const p = parseTerm(term);
    if (!p || p.negated || p.kind !== "folder") continue;
    const folder = view.folders.find((f) => nameKey(f.name) === nameKey(p.name));
    if (folder) return folder.id;
  }
  return null;
}

/** Remplace les termes `kind:oldName` par `kind:"newName"` ; null si la requête n'en contient pas. */
export function renameTermInQuery(query: string, kind: AnnotationKind, oldName: string, newName: string): string | null {
  let changed = false;
  const terms = splitTerms(query).map((term) => {
    const p = parseTerm(term);
    if (!p || p.kind !== kind || nameKey(p.name) !== nameKey(oldName)) return term;
    changed = true;
    return `${p.negated ? "-" : ""}${termFor(kind, newName)}`;
  });
  return changed ? terms.join(" ") : null;
}

/** Retire les termes `kind:name` (positifs ou négatifs) de la requête. */
export function removeTermFromQuery(query: string, kind: AnnotationKind, name: string): string {
  return splitTerms(query)
    .filter((term) => {
      const p = parseTerm(term);
      return !p || p.kind !== kind || nameKey(p.name) !== nameKey(name);
    })
    .join(" ");
}

/** Vrai si la requête contient un terme `kind:name`. */
export function queryUses(query: string, kind: AnnotationKind, name: string): boolean {
  return renameTermInQuery(query, kind, name, name) !== null;
}

/**
 * Vrai si la requête contient un opérateur `kind:` quelconque, y compris négatif, entre
 * parenthèses ou dans un OR. Large par construction (un faux positif ne coûte qu'une recherche) :
 * sert à savoir si une mutation de tags ou de dossiers peut changer les résultats affichés.
 */
export function queryMentions(query: string, kind: AnnotationKind): boolean {
  return new RegExp(`(?:^|[\\s(\\-])${kind}:`, "i").test(query);
}

/** État d'une case « tag » pour les messages `ids` : tous (true), certains ("mixed"), aucun (false). */
export function tagState(
  tagId: string,
  ids: readonly number[],
  messages: ReadonlyArray<{ id: number; tag_ids: readonly string[] }>,
): boolean | "mixed" {
  const wanted = new Set(ids);
  let withTag = 0;
  let seen = 0;
  for (const m of messages) {
    if (!wanted.has(m.id)) continue;
    seen++;
    if (m.tag_ids.includes(tagId)) withTag++;
  }
  if (withTag === 0) return false;
  return withTag === seen ? true : "mixed";
}

/** Longueur maximale d'une adresse copiée, en octets UTF-8 (comme `links::mailto_address`). */
export const MAX_ADDRESS_BYTES = 2048;

/** Caractères de contrôle, de format (bidi, largeur nulle…) et séparateurs de ligne/paragraphe Unicode. */
const INVISIBLE = /[\p{Cc}\p{Cf}\u2028\u2029]/gu;

/**
 * Adresse prête à copier : sans caractère de contrôle ni invisible (un CR/LF collé dans un
 * terminal exécuterait la suite), espaces de bord retirés ; null si vide ou de plus de
 * {@link MAX_ADDRESS_BYTES} octets. Même règle que le backend pour `mailto-requested`.
 */
export function cleanAddress(raw: string): string | null {
  const out = raw.replace(INVISIBLE, "").trim();
  if (!out || new TextEncoder().encode(out).length > MAX_ADDRESS_BYTES) return null;
  return out;
}

/** Adresse(s) d'un lien `mailto:` (sans paramètres), décodée et assainie ; null si ce n'est pas un mailto. */
export function mailtoAddress(href: string | null | undefined): string | null {
  if (!href || !/^mailto:/i.test(href)) return null;
  const raw = href.slice("mailto:".length).split("?")[0] ?? "";
  let decoded = raw;
  try {
    decoded = decodeURIComponent(raw);
  } catch {
    // séquence % invalide : adresse brute
  }
  return cleanAddress(decoded);
}

export type TagColor = (typeof TAG_COLORS)[number];

/** Couleur d'un tag ; un index hors palette (fichier modifié à la main) retombe sur la première. */
export function tagColor(index: number): TagColor {
  return TAG_COLORS[index] ?? (TAG_COLORS[0] as TagColor);
}

/** Première couleur de la palette pas encore utilisée (sinon rotation). */
export function nextTagColor(view: AnnotationsView | null): number {
  const used = new Set(view?.tags.map((t) => t.color) ?? []);
  for (let i = 0; i < TAG_COLORS.length; i++) if (!used.has(i)) return i;
  return (view?.tags.length ?? 0) % TAG_COLORS.length;
}

/** Tri d'affichage selon la langue (« À traiter » avant « Client »), casse et accents ignorés. */
export function sortByName<T extends { name: string }>(list: readonly T[], locale: string): T[] {
  let collator: Intl.Collator;
  try {
    collator = new Intl.Collator(locale, { sensitivity: "base", numeric: true });
  } catch {
    collator = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });
  }
  return [...list].sort((a, b) => collator.compare(a.name, b.name));
}

const MAX_NAME_CHARS = 60;
/** Guillemets refusés dans un nom de tag ou de dossier (contrat : le nom doit pouvoir s'écrire `tag:"…"`). */
const NAME_QUOTES = /["“”«»„]/g;

/** Nom débarrassé de ce que le backend refuse : guillemets, contrôles, espaces multiples ; ≤ 60 caractères. */
function sanitizeName(raw: string): string {
  const clean = raw.replace(NAME_QUOTES, "").replace(/\s+/g, " ").replace(INVISIBLE, "").trim();
  return Array.from(clean).slice(0, MAX_NAME_CHARS).join("").trim();
}

/** `tag:"Nom"`, `label:Nom`… : la valeur d'une requête réduite à un seul terme positif. */
const SINGLE_VALUE_TERM = /^(?:tag|label|folder):(?:"([^"]*)"?|([^"\s]+))$/i;

/**
 * Nom proposé pour un dossier créé depuis une recherche. Requête d'un seul terme `tag:` /
 * `label:` / `folder:` → sa valeur (« À traiter »), sauf si un dossier porte déjà ce nom ;
 * sinon la requête elle-même, sans guillemets ni caractères refusés par le backend.
 */
export function proposedFolderName(query: string, folders: ReadonlyArray<{ name: string }> = []): string {
  const terms = splitTerms(query.trim());
  const m = terms.length === 1 ? SINGLE_VALUE_TERM.exec(terms[0] ?? "") : null;
  if (m) {
    const value = sanitizeName(m[1] ?? m[2] ?? "");
    if (value && !folders.some((f) => nameKey(f.name) === nameKey(value))) return value;
  }
  return sanitizeName(query);
}
