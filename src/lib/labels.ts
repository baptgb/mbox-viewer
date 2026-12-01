// Libellés Gmail : ordre d'affichage, libellés « système » (non affichés en puce), teinte des puces.

import type { LabelCount } from "../api/types";
import { fold } from "./fold";

export type SystemLabel = "inbox" | "starred" | "important" | "sent" | "drafts" | "unread" | "spam" | "trash";

const SYSTEM: Record<string, SystemLabel> = {
  inbox: "inbox",
  "boite de reception": "inbox",
  starred: "starred",
  suivis: "starred",
  important: "important",
  sent: "sent",
  "messages envoyes": "sent",
  drafts: "drafts",
  brouillons: "drafts",
  unread: "unread",
  "non lus": "unread",
  spam: "spam",
  trash: "trash",
  corbeille: "trash",
};

const ORDER: SystemLabel[] = ["inbox", "starred", "important", "sent", "drafts", "unread", "spam", "trash"];

/** Libellés techniques sans intérêt en puce dans la liste. */
const HIDDEN_IN_ROW = new Set(["opened", "archived", "ouverts", "archives", "category personal", "categorie personnel"]);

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

/** Libellés à afficher en puce sur une ligne de la liste ou dans l'en-tête d'un message. */
export function chipLabels(labels: readonly string[]): string[] {
  return labels.filter((l) => !systemLabel(l) && !HIDDEN_IN_ROW.has(fold(l)));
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
