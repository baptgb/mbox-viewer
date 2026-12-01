import type { MailboxInfo } from "../api/types";

/**
 * Motif d'une mailbox `stale`, lu dans `status_message` (constantes `MSG_*` de
 * `src-tauri/src/state.rs`, voir docs/contracts.md) : fichier réellement modifié, ou index
 * inutilisable alors que le fichier n'a pas changé.
 */
export type StaleReason = "modified" | "format" | "incomplete" | "unreadable";

const REASONS: Readonly<Record<string, StaleReason>> = {
  "Fichier modifié depuis l'indexation": "modified",
  "Format d'index obsolète": "format",
  "Indexation incomplète": "incomplete",
  "Index illisible": "unreadable",
};

/** Motif d'une mailbox `stale` (« modified » par défaut) ; null pour les autres statuts. */
export function staleReason(m: Pick<MailboxInfo, "status" | "status_message">): StaleReason | null {
  if (m.status !== "stale") return null;
  return REASONS[m.status_message ?? ""] ?? "modified";
}

/**
 * Index à reconstruire sans attendre un clic : créé par une version précédente (format changé)
 * ou indexation interrompue (application quittée, annulation). Le fichier, lui, n'a pas changé.
 */
export function needsAutoRebuild(m: Pick<MailboxInfo, "status" | "status_message">): boolean {
  const reason = staleReason(m);
  return reason === "format" || reason === "incomplete";
}
