import type { AppError } from "../api/types";
import { t, type MessageKey } from "../i18n";

const KINDS: ReadonlySet<string> = new Set([
  "io",
  "mailbox_not_found",
  "message_not_found",
  "attachment_not_found",
  "invalid_query",
  "index",
  "parse",
  "cancelled",
  "other",
]);

/** Normalise toute valeur rejetée (AppError du backend, Error JS, chaîne…) en AppError. */
export function toAppError(e: unknown): AppError {
  if (typeof e === "object" && e !== null) {
    const o = e as { kind?: unknown; message?: unknown };
    if (typeof o.kind === "string" && typeof o.message === "string") {
      return { kind: (KINDS.has(o.kind) ? o.kind : "other") as AppError["kind"], message: o.message };
    }
    if (e instanceof Error) return { kind: "other", message: e.message };
  }
  if (typeof e === "string") return { kind: "other", message: e };
  return { kind: "other", message: String(e) };
}

type Params = Record<string, string | number>;

/** Nombre écrit avec séparateurs de milliers par le backend (« 612 345 ») → valeur. */
function grouped(text: string | undefined): number {
  return Number((text ?? "").replace(/\D/g, ""));
}

/**
 * Messages d'erreur du contrat d'annotations (toujours en français côté backend et mock) → clé
 * i18n. L'ordre ne compte pas : les motifs sont ancrés et disjoints.
 */
const KNOWN: ReadonlyArray<readonly [RegExp, MessageKey, (m: RegExpExecArray) => Params]> = [
  [/^Le nom ne peut pas être vide$/, "error.nameEmpty", () => ({})],
  [/^Le nom ne doit pas dépasser (\d+) caractères$/, "error.nameTooLong", (m) => ({ max: Number(m[1]) })],
  [/^Le nom ne peut pas contenir de caractère de contrôle$/, "error.nameControl", () => ({})],
  [/^Le nom ne peut pas contenir de guillemets$/, "error.nameQuotes", () => ({})],
  [/^Un tag nommé « (.*) » existe déjà$/s, "error.tagExists", (m) => ({ name: m[1] ?? "" })],
  [/^Un dossier nommé « (.*) » existe déjà$/s, "error.folderExists", (m) => ({ name: m[1] ?? "" })],
  [/^Couleur invalide : (\d+) \(attendu : 0 à (\d+)\)$/, "error.invalidColor", (m) => ({ color: m[1] ?? "", max: m[2] ?? "" })],
  [/^Tag introuvable : (.*)$/s, "error.tagNotFound", (m) => ({ id: m[1] ?? "" })],
  [/^Dossier introuvable : (.*)$/s, "error.folderNotFound", (m) => ({ id: m[1] ?? "" })],
  [
    /^Trop de résultats \(([^)]+)\) pour un dossier \(max ([^)]+)\)$/,
    "error.folderCap",
    (m) => ({ count: grouped(m[1]), max: grouped(m[2]) }),
  ],
  [/^(?:index: )?la mailbox « (.*) » n'est pas prête \(\w+\)$/s, "error.notReady", (m) => ({ name: m[1] ?? "" })],
];

/** Texte d'erreur à afficher : traduit pour les messages connus du contrat, sinon le message brut. */
export function errorMessage(e: unknown): string {
  const { message } = toAppError(e);
  for (const [re, key, params] of KNOWN) {
    const m = re.exec(message);
    if (m) return t(key, params(m));
  }
  return message;
}
