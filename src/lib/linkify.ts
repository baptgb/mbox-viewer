// Détection de liens dans un texte brut, rendu ensuite en éléments React (jamais en innerHTML).

export type TextPart = { kind: "text"; text: string } | { kind: "link"; text: string; href: string };

const LINK_RE = /\bhttps?:\/\/[^\s<>"'`]+|\bwww\.[^\s<>"'`]+|[\p{L}\p{N}._%+-]+@[\p{L}\p{N}-]+(?:\.[\p{L}\p{N}-]+)*\.\p{L}{2,}/giu;

const TRAILING = /[.,;:!?'"»)\]}>]+$/;

function trimTrailing(url: string): string {
  let out = url;
  for (;;) {
    const m = TRAILING.exec(out);
    if (!m) return out;
    // garder une parenthèse fermante équilibrée (ex. Wikipédia)
    const stripped = out.slice(0, out.length - m[0].length);
    if (m[0].startsWith(")") && (stripped.match(/\(/g)?.length ?? 0) > (stripped.match(/\)/g)?.length ?? 0)) {
      return `${stripped})`;
    }
    out = stripped;
    if (!out) return out;
  }
}

export function linkify(text: string): TextPart[] {
  const parts: TextPart[] = [];
  let last = 0;
  const pushText = (t: string) => {
    if (!t) return;
    const prev = parts[parts.length - 1];
    if (prev && prev.kind === "text") prev.text += t;
    else parts.push({ kind: "text", text: t });
  };
  LINK_RE.lastIndex = 0;
  for (let m = LINK_RE.exec(text); m; m = LINK_RE.exec(text)) {
    const raw = trimTrailing(m[0]);
    if (!raw) continue;
    pushText(text.slice(last, m.index));
    let href: string;
    if (/^https?:\/\//i.test(raw)) href = raw;
    else if (/^www\./i.test(raw)) href = `https://${raw}`;
    else href = `mailto:${raw}`;
    parts.push({ kind: "link", text: raw, href });
    last = m.index + raw.length;
    LINK_RE.lastIndex = last;
  }
  pushText(text.slice(last));
  return parts;
}

const EXTERNAL_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);

/** URL absolue à ouvrir dans le navigateur / client mail par défaut ; null pour tout autre schéma. */
export function externalUrl(href: string | null | undefined): string | null {
  if (!href) return null;
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return null;
  }
  return EXTERNAL_PROTOCOLS.has(url.protocol) ? url.href : null;
}

/** URL absolue http(s) ; null pour tout autre schéma (mailto: est traité à part : copie). */
export function httpUrl(href: string | null | undefined): string | null {
  const url = externalUrl(href);
  return url && /^https?:/i.test(url) ? url : null;
}

/** Vrai si le lien porte un schéma explicite (`tel:`, `javascript:`…), faux pour une ancre ou un lien relatif. */
export function hasExplicitScheme(href: string): boolean {
  return /^\s*[a-z][a-z0-9+.-]*:/i.test(href);
}
