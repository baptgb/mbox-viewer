// Surlignage sûr : on ne produit que des segments de texte, jamais de HTML injecté.

import { foldWithMap, fold } from "./fold";

export interface Segment {
  text: string;
  hit: boolean;
}

const NAMED: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  nbsp: " ",
};

/** Décode les entités HTML courantes (nommées de base + numériques). Les inconnues restent telles quelles. */
export function decodeEntities(s: string): string {
  return s.replace(/&(#x[0-9a-f]+|#[0-9]+|[a-z]+);/gi, (whole, body: string) => {
    if (body[0] === "#") {
      const hex = body[1] === "x" || body[1] === "X";
      const code = Number.parseInt(body.slice(hex ? 2 : 1), hex ? 16 : 10);
      if (!Number.isFinite(code) || code < 0 || code > 0x10ffff) return whole;
      try {
        return String.fromCodePoint(code);
      } catch {
        return whole;
      }
    }
    return NAMED[body.toLowerCase()] ?? whole;
  });
}

function pushSegment(out: Segment[], text: string, hit: boolean) {
  if (!text) return;
  const last = out[out.length - 1];
  if (last && last.hit === hit) last.text += text;
  else out.push({ text, hit });
}

/** Extrait backend (HTML échappé, seul `<b>` autorisé) → segments texte. */
export function parseSnippet(snippet: string): Segment[] {
  const out: Segment[] = [];
  let hit = false;
  let last = 0;
  const re = /<(\/?)b>/gi;
  for (let m = re.exec(snippet); m; m = re.exec(snippet)) {
    pushSegment(out, decodeEntities(snippet.slice(last, m.index)), hit);
    hit = m[1] !== "/";
    last = m.index + m[0].length;
  }
  pushSegment(out, decodeEntities(snippet.slice(last)), hit);
  return out;
}

const WORD = /[\p{L}\p{N}]/u;

/** Surligne les occurrences des termes (début de mot, sans accents ni casse) dans `text`. */
export function highlightText(text: string, terms: readonly string[]): Segment[] {
  const needles = [...new Set(terms.map((t) => fold(t.replace(/\*+$/, "").trim())).filter((t) => t.length > 0))];
  if (!text || needles.length === 0) return text ? [{ text, hit: false }] : [];

  const { folded, map } = foldWithMap(text);
  const ranges: Array<[number, number]> = [];
  for (const needle of needles) {
    let from = 0;
    for (let i = folded.indexOf(needle, from); i !== -1; i = folded.indexOf(needle, from)) {
      const prev = i > 0 ? folded[i - 1] : "";
      if (!prev || !WORD.test(prev)) ranges.push([i, i + needle.length]);
      from = i + 1;
    }
  }
  if (ranges.length === 0) return [{ text, hit: false }];

  ranges.sort((a, b) => a[0] - b[0]);
  const merged: Array<[number, number]> = [];
  for (const r of ranges) {
    const last = merged[merged.length - 1];
    if (last && r[0] <= last[1]) last[1] = Math.max(last[1], r[1]);
    else merged.push([r[0], r[1]]);
  }

  const out: Segment[] = [];
  let cursor = 0;
  for (const [start, end] of merged) {
    const s = map[start] ?? text.length;
    // fin : premier index d'origine après le dernier caractère plié couvert
    const e = end >= folded.length ? text.length : (map[end] ?? text.length);
    pushSegment(out, text.slice(cursor, s), false);
    pushSegment(out, text.slice(s, e), true);
    cursor = e;
  }
  pushSegment(out, text.slice(cursor), false);
  return out;
}
