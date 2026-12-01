// Petits éléments de la couche d'annotations : pastilles de tags, bouton « Copier », fantôme du glisser.

import type { MouseEvent } from "react";
import type { TagInfo } from "../api";
import { useDnd } from "../dnd";
import { t, tn } from "../i18n";
import { tagColor } from "../lib/annotations";
import { useStore } from "../store";
import { CopyIcon, MailboxIcon } from "./Icons";
import "./Annotations.css";

/** Pastilles de couleur des tags d'une ligne (3 au plus, puis « +n ») ; noms en infobulle. */
export function TagDots({ tagIds, tags, max = 3 }: { tagIds: readonly string[]; tags: ReadonlyMap<string, TagInfo>; max?: number }) {
  const list = tagIds.map((id) => tags.get(id)).filter((x): x is TagInfo => x !== undefined);
  if (list.length === 0) return null;
  const names = list.map((x) => x.name).join(", ");
  const extra = list.length - max;
  return (
    <span className="tag-dots" title={t("list.tagsTitle", { names })} data-testid="row-tags">
      {list.slice(0, max).map((tag) => (
        <span key={tag.id} className="tag-dot" style={{ background: tagColor(tag.color).bg }} />
      ))}
      {extra > 0 && <span className="tag-more">+{extra}</span>}
      <span className="visually-hidden">{t("list.tagsTitle", { names })}</span>
    </span>
  );
}

/** Bouton « Copier » d'une adresse, révélé au survol de son conteneur (`.copy-host`). */
export function CopyButton({ address, className = "" }: { address: string; className?: string }) {
  const copyAddress = useStore((s) => s.copyAddress);
  return (
    <button
      type="button"
      className={`copy-btn ${className}`}
      aria-label={t("reader.copy", { address })}
      title={t("reader.copyShort")}
      data-testid="copy-address"
      onClick={(e: MouseEvent) => {
        e.preventDefault();
        e.stopPropagation();
        void copyAddress(address);
      }}
    >
      <CopyIcon size={13} />
    </button>
  );
}

/** Fantôme qui suit le pointeur pendant le glisser de messages. */
export function DragGhost() {
  const drag = useDnd((s) => s.drag);
  if (!drag) return null;
  return (
    <div className={`drag-ghost${drag.over ? " is-over" : ""}`} style={{ left: drag.x + 14, top: drag.y + 10 }} data-testid="drag-ghost" aria-hidden="true">
      <MailboxIcon size={14} />
      {tn("dnd.count", drag.ids.length)}
    </div>
  );
}
