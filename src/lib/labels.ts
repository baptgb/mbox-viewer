// Libellés Gmail : ordre d'affichage, libellés « système » (non affichés en puce), teinte des puces.

import type { LabelCount } from "../api/types";
import { fold } from "./fold";

export type SystemLabel = "inbox" | "starred" | "important" | "sent" | "drafts" | "unread" | "spam" | "trash";

// Miroir des tables `UNREAD`, `STARRED`, `INBOX`, `SENT`, `DRAFTS`, `SPAM`, `TRASH`, `IMPORTANT` de
// src-tauri/src/query/parser.rs (noms anglais et français des libellés Gmail), clés pliées.
const SYSTEM: Record<string, SystemLabel> = {
  inbox: "inbox",
  "boite de reception": "inbox",
  starred: "starred",
  suivis: "starred",
  important: "important",
  sent: "sent",
  envoyes: "sent",
  "messages envoyes": "sent",
  drafts: "drafts",
  draft: "drafts",
  brouillons: "drafts",
  unread: "unread",
  "non lus": "unread",
  spam: "spam",
  trash: "trash",
  corbeille: "trash",
};

const ORDER: SystemLabel[] = ["inbox", "starred", "important", "sent", "drafts", "unread", "spam", "trash"];

/** Libellés techniques de Gmail (état « ouvert ») : masqués partout. */
const TECHNICAL = new Set(["opened", "ouverts"]);
/** Libellés sans intérêt en puce dans la liste. */
const HIDDEN_IN_ROW = new Set([...TECHNICAL, "archived", "archives", "category personal", "categorie personnel"]);

/** Libellé purement technique (« Opened ») : jamais affiché. */
export function isHiddenLabel(label: string): boolean {
  return TECHNICAL.has(fold(label).trim());
}

export function systemLabel(label: string): SystemLabel | null {
  return SYSTEM[fold(label).trim()] ?? null;
}

export function sortLabels(labels: readonly LabelCount[]): LabelCount[] {
  return [...labels].sort((a, b) => {
    const sa = systemLabel(a.label);
    const sb = systemLabel(b.label);
    if (sa && sb) return ORDER.indexOf(sa) - ORDER.indexOf(sb);
    if (sa) return -1;
    if (sb) return 1;
    return a.label.localeCompare(b.label);
  });
}

/** Libellés de la barre latérale : ordre système puis alphabétique, sans les libellés techniques. */
export function sidebarLabels(labels: readonly LabelCount[]): LabelCount[] {
  return sortLabels(labels.filter((l) => !isHiddenLabel(l.label)));
}

/** Libellés à afficher en puce sur une ligne de la liste ou dans l'en-tête d'un message. */
export function chipLabels(labels: readonly string[]): string[] {
  return labels.filter((l) => !systemLabel(l) && !HIDDEN_IN_ROW.has(fold(l).trim()));
}

export function hasSystemLabel(labels: readonly string[], which: SystemLabel): boolean {
  return labels.some((l) => systemLabel(l) === which);
}

/** Teinte stable (0-359) dérivée du nom. */
export function labelHue(label: string): number {
  let h = 0;
  for (let i = 0; i < label.length; i++) h = (h * 31 + label.charCodeAt(i)) >>> 0;
  return h % 360;
}
