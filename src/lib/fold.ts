// Pliage casse + accents, aligné sur le tokenizer `text` du backend (LowerCaser + AsciiFolding).

const SPECIAL: Record<string, string> = {
  œ: "oe",
  æ: "ae",
  ß: "ss",
  ø: "o",
  đ: "d",
  ł: "l",
  ı: "i",
};

function foldChar(ch: string): string {
  const lower = ch.normalize("NFD").replace(/\p{M}+/gu, "").toLowerCase();
  return SPECIAL[lower] ?? lower.replace(/\p{M}+/gu, "");
}

/** Minuscules, sans accents (« Réunion » → « reunion »). */
export function fold(s: string): string {
  let out = "";
  for (const ch of s) out += foldChar(ch);
  return out;
}

/**
 * Comme `fold`, avec `map[i]` = index (UTF-16) dans la chaîne d'origine du caractère plié `i`.
 * `map[folded.length]` vaut `s.length` (sentinelle de fin).
 */
export function foldWithMap(s: string): { folded: string; map: number[] } {
  let folded = "";
  const map: number[] = [];
  let index = 0;
  for (const ch of s) {
    const f = foldChar(ch);
    for (let k = 0; k < f.length; k++) map.push(index);
    folded += f;
    index += ch.length;
  }
  map.push(s.length);
  return { folded, map };
}
