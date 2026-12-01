// Construction de requêtes texte (recherche avancée, labels) et historique local.

/** Met une valeur entre guillemets si elle contient des espaces ou des caractères de syntaxe. */
export function quoteValue(value: string): string {
  const v = value.replace(/"/g, "").trim();
  if (v === "" || /[\s:(){}]/.test(v)) return `"${v}"`;
  return v;
}

export function labelTerm(label: string): string {
  return `label:${quoteValue(label)}`;
}

/** Découpe en termes en respectant les guillemets ("a b" reste un seul terme). */
export function splitTerms(input: string): string[] {
  return input.match(/-?(?:[^\s"]*"[^"]*"?|[^\s"]+)/g) ?? [];
}

/** Ajoute `term` à la fin de la requête s'il n'y figure pas déjà. */
export function addTermToQuery(query: string, term: string): string {
  const q = query.trim();
  if (splitTerms(q).includes(term)) return q;
  return q ? `${q} ${term}` : term;
}

export type SizeOp = "larger" | "smaller";
export type SizeUnit = "M" | "K" | "";

export interface AdvancedCriteria {
  from: string;
  to: string;
  subject: string;
  hasWords: string;
  notWords: string;
  sizeOp: SizeOp;
  size: string;
  sizeUnit: SizeUnit;
  /** YYYY-MM-DD (valeur d'un <input type="date">). */
  after: string;
  before: string;
  hasAttachment: boolean;
}

export function emptyCriteria(): AdvancedCriteria {
  return {
    from: "",
    to: "",
    subject: "",
    hasWords: "",
    notWords: "",
    sizeOp: "larger",
    size: "",
    sizeUnit: "M",
    after: "",
    before: "",
    hasAttachment: false,
  };
}

function dateValue(iso: string): string | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso.trim());
  return m ? `${m[1]}/${m[2]}/${m[3]}` : null;
}

const UNIT_BYTES: Record<SizeUnit, number> = { "": 1, K: 1024, M: 1024 * 1024 };

/**
 * Taille pour `larger:`/`smaller:`. Le parseur Rust n'accepte que des entiers : une valeur
 * décimale est convertie dans l'unité inférieure exacte (1.5M → 1536K, 0.5K → 512), sinon en octets.
 */
function sizeValue(size: number, unit: SizeUnit): string | null {
  if (Number.isSafeInteger(size)) return `${size}${unit}`;
  const bytes = Math.max(1, Math.round(size * UNIT_BYTES[unit]));
  if (!Number.isSafeInteger(bytes)) return null;
  if (bytes % UNIT_BYTES.M === 0) return `${bytes / UNIT_BYTES.M}M`;
  if (bytes % UNIT_BYTES.K === 0) return `${bytes / UNIT_BYTES.K}K`;
  return String(bytes);
}

/** Critères du formulaire « Recherche avancée » → requête texte (comme Gmail). */
export function buildAdvancedQuery(c: AdvancedCriteria): string {
  const parts: string[] = [];
  const field = (name: string, value: string) => {
    if (value.trim()) parts.push(`${name}:${quoteValue(value)}`);
  };
  field("from", c.from);
  field("to", c.to);
  field("subject", c.subject);
  if (c.hasWords.trim()) parts.push(c.hasWords.trim());
  for (const term of splitTerms(c.notWords)) {
    const t = term.replace(/^-+/, "");
    if (t && t !== '""') parts.push(`-${t}`);
  }
  if (c.hasAttachment) parts.push("has:attachment");
  const size = Number(c.size.trim().replace(",", "."));
  if (c.size.trim() && Number.isFinite(size) && size > 0) {
    const value = sizeValue(size, c.sizeUnit);
    if (value) parts.push(`${c.sizeOp}:${value}`);
  }
  const after = dateValue(c.after);
  if (after) parts.push(`after:${after}`);
  const before = dateValue(c.before);
  if (before) parts.push(`before:${before}`);
  return parts.join(" ");
}

export const HISTORY_MAX = 10;

/** Ajoute une requête en tête de l'historique (sans doublon, 10 max). */
export function pushHistory(history: readonly string[], query: string, max = HISTORY_MAX): string[] {
  const q = query.trim();
  if (!q) return history as string[];
  return [q, ...history.filter((h) => h !== q)].slice(0, max);
}
