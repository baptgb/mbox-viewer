import type { AppError } from "../api/types";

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
