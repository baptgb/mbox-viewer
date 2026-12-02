// "Folders" and "Tags" sections of the sidebar: in-place creation and renaming, context
// menu, drop targets for dragging messages.

import { useEffect, useRef, useState, type FocusEvent, type FormEvent, type MouseEvent } from "react";
import type { FolderInfo, TagInfo } from "../api";
import { dropTargetProps, useDnd } from "../dnd";
import { getLocale, t } from "../i18n";
import { folderTerm, nextTagColor, sortByName, tagColor, tagTerm } from "../lib/annotations";
import { errorMessage } from "../lib/errors";
import { queryHasTerm, selectTerm, sidebarSelectHandlers } from "../lib/query";
import { useStore } from "../store";
import { ColorGrid, colorName } from "./ColorGrid";
import { ContextMenu, type MenuEntry } from "./ContextMenu";
import { FolderIcon, MoreIcon, PlusIcon } from "./Icons";
import "./Annotations.css";

type Kind = "folder" | "tag";

interface InlineFormProps {
  kind: Kind;
  initialName?: string;
  initialColor?: number;
  /** Creation: shows the color grid for a tag. */
  withColor: boolean;
  onSubmit(name: string, color: number): Promise<void>;
  onCancel(): void;
}

/** In-place name input (creation or renaming). Enter confirms, Esc cancels. */
function InlineNameForm({ kind, initialName = "", initialColor = 0, withColor, onSubmit, onCancel }: InlineFormProps) {
  const [name, setName] = useState(initialName);
  const [color, setColor] = useState(initialColor);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const label = kind === "folder" ? t("sidebar.folderName") : t("sidebar.tagName");
  const formRef = useRef<HTMLFormElement>(null);
  useEffect(() => {
    formRef.current?.scrollIntoView({ block: "nearest" });
  }, []);

  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    if (busy) return;
    if (!name.trim() || name.trim() === initialName) {
      onCancel();
      return;
    }
    setBusy(true);
    try {
      await onSubmit(name, color);
    } catch (err) {
      setError(errorMessage(err));
      setBusy(false);
    }
  };

  const onBlur = (e: FocusEvent<HTMLFormElement>) => {
    if (e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget)) return;
    // renaming: the input is confirmed when leaving the field; empty creation: abandoned
    if (initialName) void submit();
    else if (!name.trim()) onCancel();
  };

  return (
    <form
      ref={formRef}
      className="an-form"
      onSubmit={(e) => void submit(e)}
      onBlur={onBlur}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") {
          e.preventDefault();
          onCancel();
        }
      }}
      data-testid={`${kind}-form`}
    >
      <input
        className="an-input"
        type="text"
        value={name}
        autoFocus
        maxLength={60}
        placeholder={label}
        aria-label={label}
        aria-invalid={error ? true : undefined}
        autoComplete="off"
        spellCheck={false}
        onFocus={(e) => e.currentTarget.select()}
        onChange={(e) => {
          setName(e.target.value);
          setError(null);
        }}
        data-testid={`${kind}-name-input`}
      />
      {withColor && <ColorGrid value={color} onChange={setColor} label={t("dialog.color")} />}
      {error && (
        <p className="an-error" role="alert">
          {error}
        </p>
      )}
    </form>
  );
}

interface MenuState {
  kind: Kind;
  id: string;
  x: number;
  y: number;
}

function useDropState(kind: Kind, id: string) {
  return useDnd((s) => {
    if (!s.drag) return "";
    return s.drag.over?.kind === kind && s.drag.over.id === id ? " is-drop-target" : " is-drop-candidate";
  });
}

function FolderRow({ folder, selected, onMenu, onSelect }: { folder: FolderInfo; selected: boolean; onMenu(e: MouseEvent, anchor?: boolean): void; onSelect(combine: boolean): void }) {
  const drop = useDropState("folder", folder.id);
  return (
    <li className={`an-row${drop}`} {...dropTargetProps({ kind: "folder", id: folder.id })}>
      <button
        type="button"
        className={`an-item${selected ? " is-active" : ""}`}
        aria-pressed={selected}
        title={t("sidebar.folderFilter", { name: folder.name })}
        data-testid="sidebar-folder"
        data-name={folder.name}
        {...sidebarSelectHandlers(onSelect)}
        onContextMenu={(e) => onMenu(e)}
      >
        <span className="an-icon" aria-hidden="true">
          <FolderIcon />
        </span>
        <span className="an-name">{folder.name}</span>
        <span className="an-count">{folder.count}</span>
      </button>
      <button
        type="button"
        className="icon-btn an-more"
        aria-label={t("sidebar.folderActions", { name: folder.name })}
        title={t("sidebar.folderActions", { name: folder.name })}
        aria-haspopup="menu"
        onClick={(e) => onMenu(e, true)}
      >
        <MoreIcon />
      </button>
    </li>
  );
}

function TagRow({ tag, selected, onMenu, onSelect }: { tag: TagInfo; selected: boolean; onMenu(e: MouseEvent, anchor?: boolean): void; onSelect(combine: boolean): void }) {
  const drop = useDropState("tag", tag.id);
  return (
    <li className={`an-row${drop}`} {...dropTargetProps({ kind: "tag", id: tag.id })}>
      <button
        type="button"
        className={`an-item${selected ? " is-active" : ""}`}
        aria-pressed={selected}
        title={t("sidebar.tagFilter", { name: tag.name })}
        data-testid="sidebar-tag"
        data-name={tag.name}
        {...sidebarSelectHandlers(onSelect)}
        onContextMenu={(e) => onMenu(e)}
      >
        <span className="an-icon" aria-hidden="true">
          <span className="an-dot" style={{ background: tagColor(tag.color).bg }} />
        </span>
        <span className="an-name">{tag.name}</span>
        <span className="an-count">{tag.count}</span>
      </button>
      <button
        type="button"
        className="icon-btn an-more"
        aria-label={t("sidebar.tagActions", { name: tag.name })}
        title={t("sidebar.tagActions", { name: tag.name })}
        aria-haspopup="menu"
        onClick={(e) => onMenu(e, true)}
      >
        <MoreIcon />
      </button>
    </li>
  );
}

export function SidebarAnnotations() {
  const annotations = useStore((s) => s.annotations);
  const activeQuery = useStore((s) => s.activeQuery);
  const runSearch = useStore((s) => s.runSearch);
  const addHistory = useStore((s) => s.addHistory);
  const [creating, setCreating] = useState<Kind | null>(null);
  const [editing, setEditing] = useState<{ kind: Kind; id: string } | null>(null);
  const [menu, setMenu] = useState<MenuState | null>(null);

  if (!annotations) return null;
  const locale = getLocale();
  const folders = sortByName(annotations.folders, locale);
  const tags = sortByName(annotations.tags, locale);

  const open = (q: string) => {
    addHistory(q);
    void runSearch(q);
  };
  const select = (term: string, combine: boolean) => open(selectTerm(activeQuery, term, combine));

  const openMenu = (kind: Kind, id: string) => (e: MouseEvent, anchor = false) => {
    e.preventDefault();
    if (anchor) {
      const r = e.currentTarget.getBoundingClientRect();
      setMenu({ kind, id, x: r.left, y: r.bottom + 4 });
    } else setMenu({ kind, id, x: e.clientX, y: e.clientY });
  };

  const guard = useStore.getState().guard;
  const menuEntries = (): MenuEntry[] => {
    if (!menu) return [];
    const s = useStore.getState();
    if (menu.kind === "folder") {
      const folder = annotations.folders.find((f) => f.id === menu.id);
      if (!folder) return [];
      const entries: MenuEntry[] = [
        { type: "item", key: "rename", label: t("menu.rename"), onSelect: () => setEditing({ kind: "folder", id: folder.id }), testId: "menu-rename" },
      ];
      if (folder.query !== null) {
        const q = folder.query;
        entries.push({ type: "item", key: "rerun", label: t("menu.rerun"), onSelect: () => open(q), testId: "menu-rerun" });
      }
      entries.push(
        { type: "separator", key: "sep" },
        {
          type: "item",
          key: "delete",
          label: t("menu.delete"),
          danger: true,
          onSelect: () => s.openDialog({ kind: "confirm-delete", target: "folder", id: folder.id }),
          testId: "menu-delete",
        },
      );
      return entries;
    }
    const tag = annotations.tags.find((x) => x.id === menu.id);
    if (!tag) return [];
    return [
      { type: "item", key: "rename", label: t("menu.rename"), onSelect: () => setEditing({ kind: "tag", id: tag.id }), testId: "menu-rename" },
      {
        type: "submenu",
        key: "color",
        label: t("menu.color"),
        testId: "menu-color",
        entries: Array.from({ length: 16 }, (_, i) => ({
          type: "item" as const,
          key: `c${i}`,
          label: colorName(i),
          swatch: tagColor(i).bg,
          checked: tag.color === i,
          onSelect: () => void guard(s.updateTag(tag.id, { color: i })),
          testId: `menu-color-${i}`,
        })),
      },
      { type: "separator", key: "sep" },
      {
        type: "item",
        key: "delete",
        label: t("menu.delete"),
        danger: true,
        onSelect: () => s.openDialog({ kind: "confirm-delete", target: "tag", id: tag.id }),
        testId: "menu-delete",
      },
    ];
  };

  const menuItem = menu
    ? menu.kind === "folder"
      ? annotations.folders.find((f) => f.id === menu.id)
      : annotations.tags.find((x) => x.id === menu.id)
    : undefined;

  return (
    <>
      <section className="sb-annots" data-testid="sidebar-folders" aria-labelledby="sb-folders-title">
        <div className="sb-section-head">
          <h2 id="sb-folders-title">{t("sidebar.folders")}</h2>
          <button
            type="button"
            className="icon-btn"
            onClick={() => setCreating("folder")}
            aria-label={t("sidebar.newFolder")}
            title={t("sidebar.newFolder")}
            data-testid="new-folder"
          >
            <PlusIcon />
          </button>
        </div>
        <ul className="sb-list an-list">
          {creating === "folder" && (
            <li className="an-editing">
              <InlineNameForm
                kind="folder"
                withColor={false}
                onCancel={() => setCreating(null)}
                onSubmit={async (name) => {
                  await useStore.getState().createFolder(name, null);
                  setCreating(null);
                }}
              />
            </li>
          )}
          {folders.map((folder) =>
            editing?.kind === "folder" && editing.id === folder.id ? (
              <li key={folder.id} className="an-editing">
                <InlineNameForm
                  kind="folder"
                  initialName={folder.name}
                  withColor={false}
                  onCancel={() => setEditing(null)}
                  onSubmit={async (name) => {
                    await useStore.getState().renameFolder(folder.id, name);
                    setEditing(null);
                  }}
                />
              </li>
            ) : (
              <FolderRow
                key={folder.id}
                folder={folder}
                selected={queryHasTerm(activeQuery, folderTerm(folder.name))}
                onSelect={(combine) => select(folderTerm(folder.name), combine)}
                onMenu={openMenu("folder", folder.id)}
              />
            ),
          )}
          {folders.length === 0 && creating !== "folder" && <li className="an-empty">{t("sidebar.noFolders")}</li>}
        </ul>
      </section>

      <section className="sb-annots" data-testid="sidebar-tags" aria-labelledby="sb-tags-title">
        <div className="sb-section-head">
          <h2 id="sb-tags-title">{t("sidebar.tags")}</h2>
          <button
            type="button"
            className="icon-btn"
            onClick={() => setCreating("tag")}
            aria-label={t("sidebar.newTag")}
            title={t("sidebar.newTag")}
            data-testid="new-tag"
          >
            <PlusIcon />
          </button>
        </div>
        <ul className="sb-list an-list">
          {creating === "tag" && (
            <li className="an-editing">
              <InlineNameForm
                kind="tag"
                withColor
                initialColor={nextTagColor(annotations)}
                onCancel={() => setCreating(null)}
                onSubmit={async (name, color) => {
                  await useStore.getState().createTag(name, color);
                  setCreating(null);
                }}
              />
            </li>
          )}
          {tags.map((tag) =>
            editing?.kind === "tag" && editing.id === tag.id ? (
              <li key={tag.id} className="an-editing">
                <InlineNameForm
                  kind="tag"
                  initialName={tag.name}
                  withColor={false}
                  onCancel={() => setEditing(null)}
                  onSubmit={async (name) => {
                    await useStore.getState().updateTag(tag.id, { name });
                    setEditing(null);
                  }}
                />
              </li>
            ) : (
              <TagRow
                key={tag.id}
                tag={tag}
                selected={queryHasTerm(activeQuery, tagTerm(tag.name))}
                onSelect={(combine) => select(tagTerm(tag.name), combine)}
                onMenu={openMenu("tag", tag.id)}
              />
            ),
          )}
          {tags.length === 0 && creating !== "tag" && <li className="an-empty">{t("sidebar.noTags")}</li>}
        </ul>
      </section>

      {menu && menuItem && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          label={t(menu.kind === "folder" ? "sidebar.folderActions" : "sidebar.tagActions", { name: menuItem.name })}
          entries={menuEntries()}
          onClose={() => setMenu(null)}
        />
      )}
    </>
  );
}
