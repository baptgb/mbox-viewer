// Annotations du mode mock (tags, dossiers virtuels), en mémoire, par mailbox. Reproduit les règles
// du contrat (docs/contracts.md « Couche d'annotations ») : erreurs AppError {kind: "other"}.

import type { AnnotationsView, AppError, FolderInfo, TagInfo } from "./types";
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

/** Résolution des opérateurs `tag:` / `folder:` et décoration des résumés (mockSearch). */
export interface AnnotationResolver {
  tagMembers(name: string): ReadonlySet<number> | null;
  folderMembers(name: string): ReadonlySet<number> | null;
  decorate(id: number): { tag_ids: string[]; folder_ids: string[] };
}

// `char::is_control` (Rust) : catégorie Unicode Cc.
const CONTROL = /\p{Cc}/u;
const QUOTES = /["“”«»„]/;

function other(message: string): AppError {
  return { kind: "other", message };
}

function key(name: string): string {
  return name.trim().toLowerCase();
}

/** Ordre de `String` en Rust : points de code (≠ unités UTF-16 de `<` en JS). */
function compareCodePoints(x: string, y: string): number {
  const a = Array.from(x, (c) => c.codePointAt(0) ?? 0);
  const b = Array.from(y, (c) => c.codePointAt(0) ?? 0);
  for (let i = 0; i < Math.min(a.length, b.length); i++) {
    const d = (a[i] ?? 0) - (b[i] ?? 0);
    if (d !== 0) return d;
  }
  return a.length - b.length;
}

/** Tri de `AnnotationStore::view` : nom en minuscules, puis id. */
function byName<T extends { id: string; name: string }>(a: T, b: T): number {
  return compareCodePoints(key(a.name), key(b.name)) || compareCodePoints(a.id, b.id);
}

/** `group_thousands` (Rust) : 500000 → « 500 000 ». */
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

  /** Mêmes règles et messages que `annotations::validate_name` (Rust). */
  private validName(name: string): string {
    const trimmed = name.trim();
    if (!trimmed) throw other("Le nom ne peut pas être vide");
    if (Array.from(trimmed).length > MAX_NAME_LEN) throw other(`Le nom ne doit pas dépasser ${MAX_NAME_LEN} caractères`);
    if (CONTROL.test(trimmed)) throw other("Le nom ne peut pas contenir de caractère de contrôle");
    // le nom doit pouvoir s'écrire `tag:"…"` / `folder:"…"` dans une requête
    if (QUOTES.test(trimmed)) throw other("Le nom ne peut pas contenir de guillemets");
    return trimmed;
  }

  /** `check_unique_tag` / `check_unique_folder` (Rust), après validation du nom et de la couleur. */
  private checkUnique(name: string, kind: "tag" | "folder", existing: Iterable<{ id: string; name: string }>, selfId?: string): void {
    for (const item of existing) {
      if (item.id !== selfId && key(item.name) === key(name)) {
        throw other(kind === "tag" ? `Un tag nommé « ${name} » existe déjà` : `Un dossier nommé « ${name} » existe déjà`);
      }
    }
  }

  private validColor(color: number): number {
    if (!Number.isInteger(color) || color < 0 || color >= TAG_COLORS.length) {
      throw other(`Couleur invalide : ${color} (attendu : 0 à ${TAG_COLORS.length - 1})`);
    }
    return color;
  }

  private tag(id: string): StoredTag {
    const t = this.tags.get(id);
    if (!t) throw other(`Tag introuvable : ${id}`);
    return t;
  }

  private folder(id: string): StoredFolder {
    const f = this.folders.get(id);
    if (!f) throw other(`Dossier introuvable : ${id}`);
    return f;
  }

  /** Ids valides de la mailbox (les autres sont ignorés, comme le backend). */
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
    // requête trim ; vide → null (comme le Rust)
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

  /** `add_search_to_folder` : plus de FOLDER_ADD_CAP résultats → erreur, rien n'est ajouté. */
  addSearchResults(folderId: string, ids: readonly number[]): void {
    this.folder(folderId);
    if (ids.length > FOLDER_ADD_CAP) {
      throw other(`Trop de résultats (${groupThousands(ids.length)}) pour un dossier (max ${groupThousands(FOLDER_ADD_CAP)})`);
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
