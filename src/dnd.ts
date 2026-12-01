// État du glisser-déposer de messages vers un dossier ou un tag de la barre latérale.

import { create } from "zustand";
import { tn } from "./i18n";
import { trackPointerDrag } from "./lib/pointerDrag";
import { useStore } from "./store";

export interface DropTarget {
  kind: "folder" | "tag";
  id: string;
}

export interface DragState {
  ids: number[];
  x: number;
  y: number;
  over: DropTarget | null;
}

interface DndState {
  drag: DragState | null;
  /** Un glisser vient de se terminer : le clic qui suit ne doit pas changer la sélection. */
  suppressClick: boolean;
}

export const useDnd = create<DndState>()(() => ({ drag: null, suppressClick: false }));

/** Attributs à poser sur une cible de dépôt. */
export function dropTargetProps(target: DropTarget) {
  return { "data-drop-kind": target.kind, "data-drop-id": target.id };
}

export function dropTargetOf(el: Element | null): DropTarget | null {
  const host = el?.closest("[data-drop-kind][data-drop-id]");
  if (!host) return null;
  const kind = host.getAttribute("data-drop-kind");
  const id = host.getAttribute("data-drop-id");
  if ((kind !== "folder" && kind !== "tag") || !id) return null;
  return { kind, id };
}

export function sameTarget(a: DropTarget | null, b: DropTarget | null): boolean {
  return a?.kind === b?.kind && a?.id === b?.id;
}

/** À appeler dans le gestionnaire de clic d'une ligne : vrai (et consommé) si un glisser vient de finir. */
export function consumeSuppressedClick(): boolean {
  if (!useDnd.getState().suppressClick) return false;
  useDnd.setState({ suppressClick: false });
  return true;
}

let stop: (() => void) | null = null;

/** Démarre le suivi d'un glisser potentiel depuis une ligne (pointerdown, bouton principal). */
export function beginRowDrag(e: { clientX: number; clientY: number; pointerId: number }, rowId: number) {
  stop?.();
  useDnd.setState({ suppressClick: false });
  stop = trackPointerDrag({
    startX: e.clientX,
    startY: e.clientY,
    pointerId: e.pointerId,
    onStart(x, y) {
      const ids = useStore.getState().targetIds(rowId);
      useDnd.setState({ drag: { ids, x, y, over: null } });
      document.body.classList.add("is-dragging");
    },
    onMove(x, y, under) {
      const cur = useDnd.getState().drag;
      if (!cur) return;
      const over = dropTargetOf(under);
      useDnd.setState({ drag: { ...cur, x, y, over: sameTarget(over, cur.over) ? cur.over : over } });
    },
    onDrop(under) {
      const cur = useDnd.getState().drag;
      finish();
      const target = dropTargetOf(under);
      if (cur && target) void dropOn(target, cur.ids);
    },
    onCancel() {
      finish();
    },
  });
}

function finish() {
  stop = null;
  document.body.classList.remove("is-dragging");
  useDnd.setState({ drag: null, suppressClick: true });
}

/** Annule un glisser en cours (démontage, changement de mailbox). */
export function cancelDrag() {
  stop?.();
  stop = null;
  document.body.classList.remove("is-dragging");
  useDnd.setState({ drag: null, suppressClick: false });
}

async function dropOn(target: DropTarget, ids: number[]) {
  const s = useStore.getState();
  const ann = s.annotations;
  if (!ann || ids.length === 0) return;
  if (target.kind === "folder") {
    const folder = ann.folders.find((f) => f.id === target.id);
    if (!folder) return;
    const ok = await s.guard(s.addToFolder(folder.id, ids).then(() => true));
    if (ok) s.pushToast("success", tn("toast.addedToFolder", ids.length, { name: folder.name }));
  } else {
    const tag = ann.tags.find((x) => x.id === target.id);
    if (!tag) return;
    const ok = await s.guard(s.setTags(ids, [tag.id], []).then(() => true));
    if (ok) s.pushToast("success", tn("toast.tagApplied", ids.length, { name: tag.name }));
  }
}

