// Formatage d'affichage (dates, tailles, adresses). Locale = étiquette BCP 47 ("fr", "en-GB"…).

import type { Address } from "../api/types";

function sameDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

function safeFormat(locale: string, options: Intl.DateTimeFormatOptions, date: Date): string {
  try {
    return new Intl.DateTimeFormat(locale, options).format(date);
  } catch {
    return date.toISOString();
  }
}

/** Date courte de la liste : aujourd'hui → heure, cette année → « 12 mars », sinon date complète. */
export function formatListDate(ts: number | null, now: Date, locale: string): string {
  if (ts === null || !Number.isFinite(ts)) return "";
  const d = new Date(ts * 1000);
  if (Number.isNaN(d.getTime())) return "";
  if (sameDay(d, now)) return safeFormat(locale, { hour: "2-digit", minute: "2-digit" }, d);
  if (d.getFullYear() === now.getFullYear()) return safeFormat(locale, { day: "numeric", month: "short" }, d);
  return safeFormat(locale, { day: "2-digit", month: "2-digit", year: "numeric" }, d);
}

/** Date complète (infobulle, en-têtes du message). */
export function formatFullDate(ts: number | null, locale: string): string {
  if (ts === null || !Number.isFinite(ts)) return "";
  const d = new Date(ts * 1000);
  if (Number.isNaN(d.getTime())) return "";
  return safeFormat(locale, { dateStyle: "full", timeStyle: "short" }, d);
}

const UNITS_FR = ["o", "Ko", "Mo", "Go", "To"];
const UNITS_EN = ["B", "KB", "MB", "GB", "TB"];

/** Taille lisible en base 1024 (« 1,5 Ko », « 25 MB »). */
export function formatSize(bytes: number, locale: string): string {
  const units = locale.toLowerCase().startsWith("fr") ? UNITS_FR : UNITS_EN;
  let value = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  let text: string;
  try {
    text = new Intl.NumberFormat(locale, { maximumFractionDigits: unit > 0 && value < 10 ? 1 : 0 }).format(value);
  } catch {
    text = String(Math.round(value));
  }
  return `${text} ${units[unit]}`;
}

/** Nombre localisé (séparateur de milliers). */
export function formatNumber(n: number, locale: string): string {
  try {
    return new Intl.NumberFormat(locale).format(n);
  } catch {
    return String(n);
  }
}

/** Nom affichable d'une adresse : nom, sinon adresse, sinon "". */
export function formatAddress(a: Address): string {
  const name = a.name?.trim();
  if (name) return name;
  return a.address?.trim() ?? "";
}

/** Liste d'adresses ; `full` → « Nom <adresse> ». */
export function formatAddressList(list: readonly Address[], full = false): string {
  return list
    .map((a) => {
      const name = a.name?.trim();
      const address = a.address?.trim();
      if (full && name && address) return `${name} <${address}>`;
      return name || address || "";
    })
    .filter(Boolean)
    .join(", ");
}
