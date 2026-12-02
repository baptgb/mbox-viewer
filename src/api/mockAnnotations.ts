// Annotations for the mock mode (tags, virtual folders), in memory, per mailbox. Reproduces the
// contract rules (docs/contracts.md, annotations layer): AppError {kind: "other"} errors with the
// codes and params of docs/messages.md.

import { codedError } from "./mockMessages";
import type { AnnotationsView, FolderInfo, TagInfo } from "./types";
import { TAG_COLORS } from "./types";

export const MAX_NAME_LEN = 60;
export const FOLDER_ADD_CAP = 500_000;

interface StoredTag {
  id: string;
  name: string;
  color: number;
  created_at: number;
}

interface StoredFolder {
  id: string;
  name: string;
  query: string | null;
  created_at: number;
}

/** Resolution of the `tag:` / `folder:` operators and decoration of summaries (mockSearch). */
export interface AnnotationResolver {
  tagMembers(name: string): ReadonlySet<number> | null;
  folderMembers(name: string): ReadonlySet<number> | null;
  decorate(id: number): { tag_ids: string[]; folder_ids: string[] };
}

// `char::is_control` (Rust): Unicode category Cc.
const CONTROL = /\p{Cc}/u;
const QUOTES = /["“”«»„]/;

function key(name: string): string {
  return name.trim().toLowerCase();
}

/** Ordering of `String` in Rust: code points (not the UTF-16 units compared by `<` in JS). */
function compareCodePoints(x: string, y: string): number {
  const a = Array.from(x, (c) => c.codePointAt(0) ?? 0);
  const b = Array.from(y, (c) => c.codePointAt(0) ?? 0);
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    const d = (a[i] ?? 0) - (b[i] ?? 0);
    if (d !== 0) return d;
  }
  return a.length - b.length;
}

/** Sort order of `AnnotationStore::view`: lowercase name, then id. */
function byName<T extends { id: string; name: string }>(a: T, b: T): number {
  return compareCodePoints(key(a.name), key(b.name)) || compareCodePoints(a.id, b.id);
}

// Query lexer (`query::lexer`, Rust): straight or typographic quotation marks.
const OPEN_QUOTES = ['"', "“", "«", "„"];
const CLOSE_QUOTES = ['"', "”", "»", "“"];
const OPERATORS = new Set([
  "from", "to", "cc", "bcc", "subject", "body", "filename", "label", "has", "is", "in",
  "before", "after", "older_than", "newer_than", "larger", "smaller", "thread", "tag", "folder",
]);
// `char::is_whitespace` (Rust): Unicode White_Space property.
const WHITESPACE = /^\p{White_Space}$/u;
const isWhitespace = (c: string): boolean => WHITESPACE.test(c);
const isQuote = (c: string): boolean => OPEN_QUOTES.includes(c) || CLOSE_QUOTES.includes(c);
const isDelimiter = (c: string): boolean => isWhitespace(c) || "(){}|".includes(c) || isQuote(c);
/** `str::trim` (Rust): leading and trailing Unicode whitespace. */
const rustTrim = (s: string): string => s.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, "");

/** `phrase_end` (Rust): position after the phrase opened at `open` (end of input if unclosed). */
function phraseEnd(chars: readonly string[], open: number): number {
  for (let j = open + 1; j < chars.length; j++) if (CLOSE_QUOTES.includes(chars[j] ?? "")) return j + 1;
  return chars.length;
}

/**
 * Port of `query::rename_annotation_term` (Rust): rewrites the `tag:<old>` / `folder:<old>` terms
 * (case and surrounding whitespace ignored) as `tag:"<new>"` / `folder:"<new>"`, following the lexer
 * rules (phrases, values of other operators, negation and parentheses preserved). `null` when no
 * term refers to `old`.
 */
export function renameAnnotationTerm(input: string, operator: "tag" | "folder", old: string, next: string): string | null {
  const wanted = rustTrim(old).toLowerCase();
  const chars = Array.from(input);
  const len = chars.length;
  const spans: Array<[number, number]> = [];
  let i = 0;
  while (i < len) {
    const c = chars[i] ?? "";
    if (isWhitespace(c) || (isDelimiter(c) && !OPEN_QUOTES.includes(c))) {
      i++;
      continue;
    }
    if (OPEN_QUOTES.includes(c)) {
      i = phraseEnd(chars, i);
      continue;
    }
    // Word (possibly `field:` immediately followed by its value).
    const start = i;
    let field: string | null = null;
    while (i < len && !isDelimiter(chars[i] ?? "")) {
      if (chars[i] === ":") {
        const name = chars.slice(start, i).join("").replace(/^-+/, "").toLowerCase();
        field = OPERATORS.has(name) ? name : null;
        i++;
        break;
      }
      i++;
    }
    if (field === null) {
      // Word without a known operator: any colon stays inside the word.
      while (i < len && !isDelimiter(chars[i] ?? "")) i++;
      continue;
    }
    // Value: a phrase, or a word read as is (colons included) up to the delimiter.
    const valueStart = i;
    let value: string;
    let valueEnd: number;
    if (i < len && OPEN_QUOTES.includes(chars[i] ?? "")) {
      const end = phraseEnd(chars, i);
      const close = end > i + 1 && end <= len && CLOSE_QUOTES.includes(chars[end - 1] ?? "") ? end - 1 : end;
      value = chars.slice(i + 1, Math.max(close, i + 1)).join("");
      valueEnd = end;
    } else {
      while (i < len && !isDelimiter(chars[i] ?? "")) i++;
      value = chars.slice(valueStart, i).join("");
      valueEnd = i;
    }
    i = valueEnd;
    const v = rustTrim(value);
    if (field === operator && v !== "" && v.toLowerCase() === wanted) spans.push([valueStart, valueEnd]);
  }
  if (spans.length === 0) return null;
  let out = "";
  let last = 0;
  for (const [start, end] of spans) {
    out += chars.slice(last, start).join("") + `"${rustTrim(next)}"`;
    last = end;
  }
  return out + chars.slice(last).join("");
}

/** `group_thousands` (Rust): 500000 → "500 000". */
function groupThousands(n: number): string {
  return String(n).replace(/\B(?=(\d{3})+$)/g, " ");
}

export class MockAnnotations implements AnnotationResolver {
  private readonly tags = new Map<string, StoredTag>();
  private readonly folders = new Map<string, StoredFolder>();
  private readonly tagMembersById = new Map<string, Set<number>>();
  private readonly folderMembersById = new Map<string, Set<number>>();
  private seq = 0;

  constructor(private readonly messageCount: () => number) {}

  private nextId(prefix: "t" | "f"): string {
    this.seq++;
    return `${prefix}_${this.seq.toString(16).padStart(4, "0")}`;
  }

  private now(): number {
    return Math.floor(Date.now() / 1000);
  }

  /** Same rules and messages as `annotations::validate_name` (Rust). */
  private validName(name: string): string {
    const trimmed = name.trim();
    if (!trimmed) throw codedError("other", "name_empty");
    if (Array.from(trimmed).length > MAX_NAME_LEN) throw codedError("other", "name_too_long", { max: String(MAX_NAME_LEN) });
    if (CONTROL.test(trimmed)) throw codedError("other", "name_control_chars");
    // the name must be writable as `tag:"…"` / `folder:"…"` in a query
    if (QUOTES.test(trimmed)) throw codedError("other", "name_quotes");
    return trimmed;
  }

  /** `check_unique_tag` / `check_unique_folder` (Rust), after validating the name and the color. */
  private checkUnique(name: string, kind: "tag" | "folder", existing: Iterable<{ id: string; name: string }>, selfId?: string): void {
    for (const item of existing) {
      if (item.id !== selfId && key(item.name) === key(name)) {
        throw codedError("other", kind === "tag" ? "tag_exists" : "folder_exists", { name });
      }
    }
  }

  private validColor(color: number): number {
    if (!Number.isInteger(color) || color < 0 || color >= TAG_COLORS.length) {
      throw codedError("other", "invalid_color", { color: String(color), max: String(TAG_COLORS.length - 1) });
    }
    return color;
  }

  private tag(id: string): StoredTag {
    const t = this.tags.get(id);
    if (!t) throw codedError("other", "tag_not_found", { id });
    return t;
  }

  private folder(id: string): StoredFolder {
    const f = this.folders.get(id);
    if (!f) throw codedError("other", "folder_not_found", { id });
    return f;
  }

  /** Valid ids of the mailbox (the others are ignored, like the backend does). */
  private validIds(ids: readonly number[]): number[] {
    const n = this.messageCount();
    return ids.filter((id) => Number.isInteger(id) && id >= 0 && id < n);
  }

  view(mailboxId: string): AnnotationsView {
    const tags: TagInfo[] = [...this.tags.values()].sort(byName).map((t) => ({
      id: t.id,
      name: t.name,
      color: t.color,
      count: this.tagMembersById.get(t.id)?.size ?? 0,
    }));
    const folders: FolderInfo[] = [...this.folders.values()].sort(byName).map((f) => ({
      id: f.id,
      name: f.name,
      query: f.query,
      count: this.folderMembersById.get(f.id)?.size ?? 0,
      created_at: f.created_at,
    }));
    return { mailbox_id: mailboxId, tags, folders };
  }

  createTag(name: string, color: number): string {
    const clean = this.validName(name);
    const valid = this.validColor(color);
    this.checkUnique(clean, "tag", this.tags.values());
    const id = this.nextId("t");
    this.tags.set(id, { id, name: clean, color: valid, created_at: this.now() });
    this.tagMembersById.set(id, new Set());
    return id;
  }

  updateTag(id: string, patch: { name?: string | null; color?: number | null }): void {
    const tag = this.tag(id);
    const name = patch.name == null ? tag.name : this.validName(patch.name);
    const color = patch.color == null ? tag.color : this.validColor(patch.color);
    if (patch.name != null) this.checkUnique(name, "tag", this.tags.values(), id);
    this.tags.set(id, { ...tag, name, color });
    if (patch.name != null) this.renameInFolderQueries("tag", tag.name, name);
  }

  /** `rename_in_folder_queries` (Rust): keeps the saved folder queries accurate. */
  private renameInFolderQueries(operator: "tag" | "folder", old: string, next: string): void {
    if (old === next) return;
    for (const folder of this.folders.values()) {
      const rewritten = folder.query === null ? null : renameAnnotationTerm(folder.query, operator, old, next);
      if (rewritten !== null) folder.query = rewritten;
    }
  }

  deleteTag(id: string): void {
    this.tag(id);
    this.tags.delete(id);
    this.tagMembersById.delete(id);
  }

  createFolder(name: string, query: string | null): string {
    const clean = this.validName(name);
    this.checkUnique(clean, "folder", this.folders.values());
    const id = this.nextId("f");
    // trimmed query; empty → null (like the Rust code)
    const q = query?.trim() || null;
    this.folders.set(id, { id, name: clean, query: q, created_at: this.now() });
    this.folderMembersById.set(id, new Set());
    return id;
  }

  renameFolder(id: string, name: string): void {
    const folder = this.folder(id);
    const clean = this.validName(name);
    this.checkUnique(clean, "folder", this.folders.values(), id);
    this.folders.set(id, { ...folder, name: clean });
    this.renameInFolderQueries("folder", folder.name, clean);
  }

  deleteFolder(id: string): void {
    this.folder(id);
    this.folders.delete(id);
    this.folderMembersById.delete(id);
  }

  setMessageTags(ids: readonly number[], add: readonly string[], remove: readonly string[]): void {
    for (const id of [...add, ...remove]) this.tag(id);
    const valid = this.validIds(ids);
    for (const tagId of add) {
      const set = this.tagMembersById.get(tagId);
      if (set) for (const id of valid) set.add(id);
    }
    for (const tagId of remove) {
      const set = this.tagMembersById.get(tagId);
      if (set) for (const id of valid) set.delete(id);
    }
  }

  /** `add_search_to_folder`: more than FOLDER_ADD_CAP results → error, nothing is added. */
  addSearchResults(folderId: string, ids: readonly number[]): void {
    this.folder(folderId);
    if (ids.length > FOLDER_ADD_CAP) {
      throw codedError(
        "other",
        "folder_cap",
        { count: String(ids.length), max: String(FOLDER_ADD_CAP) },
        { count: groupThousands(ids.length), max: groupThousands(FOLDER_ADD_CAP) },
      );
    }
    this.addToFolder(folderId, ids);
  }

  addToFolder(folderId: string, ids: readonly number[]): void {
    this.folder(folderId);
    const set = this.folderMembersById.get(folderId);
    if (set) for (const id of this.validIds(ids)) set.add(id);
  }

  removeFromFolder(folderId: string, ids: readonly number[]): void {
    this.folder(folderId);
    const set = this.folderMembersById.get(folderId);
    if (set) for (const id of ids) set.delete(id);
  }

  tagMembers(name: string): ReadonlySet<number> | null {
    const tag = [...this.tags.values()].find((t) => key(t.name) === key(name));
    return tag ? (this.tagMembersById.get(tag.id) ?? new Set()) : null;
  }

  folderMembers(name: string): ReadonlySet<number> | null {
    const folder = [...this.folders.values()].find((f) => key(f.name) === key(name));
    return folder ? (this.folderMembersById.get(folder.id) ?? new Set()) : null;
  }

  decorate(id: number): { tag_ids: string[]; folder_ids: string[] } {
    const tag_ids: string[] = [];
    const folder_ids: string[] = [];
    for (const [tagId, set] of this.tagMembersById) if (set.has(id)) tag_ids.push(tagId);
    for (const [folderId, set] of this.folderMembersById) if (set.has(id)) folder_ids.push(folderId);
    return { tag_ids, folder_ids };
  }
}
