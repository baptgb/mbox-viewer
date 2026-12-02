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

/** Normalizes any rejected value (backend AppError, JS Error, string…) into an AppError. */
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

/** Number written with thousands separators by the backend ("612 345") → value. */
function grouped(text: string | undefined): number {
  return Number((text ?? "").replace(/\D/g, ""));
}

/**
 * Error messages of the annotations contract (always in English on the backend and mock side, see
 * docs/messages.md) → i18n key. Order does not matter: the patterns are anchored and disjoint.
 */
const KNOWN: ReadonlyArray<readonly [RegExp, MessageKey, (m: RegExpExecArray) => Params]> = [
  [/^The name cannot be empty$/, "error.nameEmpty", () => ({})],
  [/^The name cannot exceed (\d+) characters$/, "error.nameTooLong", (m) => ({ max: Number(m[1]) })],
  [/^The name cannot contain control characters$/, "error.nameControl", () => ({})],
  [/^The name cannot contain quotation marks$/, "error.nameQuotes", () => ({})],
  [/^A tag named "(.*)" already exists$/s, "error.tagExists", (m) => ({ name: m[1] ?? "" })],
  [/^A folder named "(.*)" already exists$/s, "error.folderExists", (m) => ({ name: m[1] ?? "" })],
  [/^Invalid color: (\d+) \(expected 0 to (\d+)\)$/, "error.invalidColor", (m) => ({ color: m[1] ?? "", max: m[2] ?? "" })],
  [/^Tag not found: (.*)$/s, "error.tagNotFound", (m) => ({ id: m[1] ?? "" })],
  [/^Folder not found: (.*)$/s, "error.folderNotFound", (m) => ({ id: m[1] ?? "" })],
  [
    /^Too many results \(([^)]+)\) for a folder \(max ([^)]+)\)$/,
    "error.folderCap",
    (m) => ({ count: grouped(m[1]), max: grouped(m[2]) }),
  ],
  [/^(?:index: )?mailbox "(.*)" is not ready \(\w+\)$/s, "error.notReady", (m) => ({ name: m[1] ?? "" })],
];

/** Error text to display: translated for the known contract messages, otherwise the raw message. */
export function errorMessage(e: unknown): string {
  const { message } = toAppError(e);
  for (const [re, key, params] of KNOWN) {
    const m = re.exec(message);
    if (m) return t(key, params(m));
  }
  return message;
}
