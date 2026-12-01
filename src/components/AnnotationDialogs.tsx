// Dialogues de la couche d'annotations : nouveau tag, nouveau dossier, confirmation de suppression.

import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { t, tn } from "../i18n";
import { nextTagColor } from "../lib/annotations";
import { errorMessage } from "../lib/errors";
import { useStore, type DialogRequest } from "../store";
import { ColorGrid } from "./ColorGrid";
import "./Annotations.css";

/** Éléments atteignables au clavier dans `root`, dans l'ordre du document. */
function tabbables(root: HTMLElement): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>("button, input, select, textarea, a[href], [tabindex]")).filter(
    (el) => el.tabIndex >= 0 && !el.hasAttribute("disabled"),
  );
}

function Modal({ title, onClose, children, testId }: { title: string; onClose(): void; children: ReactNode; testId: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  useEffect(() => {
    const previous = document.activeElement;
    const first = ref.current?.querySelector<HTMLElement>("input, [data-autofocus]");
    first?.focus();
    // Modal : écouté au niveau du document (phase de capture), pour que le clavier reste dans le
    // dialogue même si le focus en est sorti (clic sur une zone non focalisable) : Tab boucle sur
    // ses éléments, Échap le ferme, et aucun raccourci global ne s'exécute derrière lui.
    const onKey = (e: KeyboardEvent) => {
      const dlg = ref.current;
      if (!dlg) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onCloseRef.current();
        return;
      }
      const active = document.activeElement;
      const inside = active instanceof Node && dlg.contains(active);
      if (e.key === "Tab") {
        const items = tabbables(dlg);
        const head = items[0];
        const tail = items[items.length - 1];
        if (!head || !tail) {
          e.preventDefault();
          return;
        }
        if (!inside) {
          e.preventDefault();
          (e.shiftKey ? tail : head).focus();
        } else if (e.shiftKey && active === head) {
          e.preventDefault();
          tail.focus();
        } else if (!e.shiftKey && active === tail) {
          e.preventDefault();
          head.focus();
        }
        return;
      }
      if (!inside) e.stopPropagation();
    };
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("keydown", onKey, true);
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true });
    };
  }, []);
  return (
    <div className="dlg-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={ref}
        className="dlg"
        role="dialog"
        aria-modal="true"
        aria-labelledby="dlg-title"
        data-testid={testId}
        // le dialogue capte le clavier : pas de raccourci global pendant la saisie
        onKeyDown={(e) => e.stopPropagation()}
      >
        <h2 id="dlg-title" className="dlg-title">
          {title}
        </h2>
        {children}
      </div>
    </div>
  );
}

function NameDialog({ request }: { request: Extract<DialogRequest, { kind: "new-tag" | "new-folder" }> }) {
  const close = useStore((s) => s.closeDialog);
  const annotations = useStore((s) => s.annotations);
  const total = useStore((s) => s.total);
  const isTag = request.kind === "new-tag";
  const [name, setName] = useState(request.kind === "new-folder" ? request.name : "");
  const [color, setColor] = useState(() => nextTagColor(annotations));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Tag ou dossier déjà créé alors que son application a échoué (mailbox devenue indisponible,
  // plafond dépassé…) : un nouvel essai ne refait que l'application, sans recréer (« existe déjà »).
  const [created, setCreated] = useState<{ id: string; name: string } | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true);
    setError(null);
    const s = useStore.getState();
    let target = created;
    try {
      if (!target) {
        const item = request.kind === "new-tag" ? await s.createTag(name, color) : await s.createFolder(name, request.fromSearch ? request.query : null);
        target = { id: item.id, name: item.name };
        setCreated(target);
      }
      if (request.kind === "new-tag") {
        if (request.ids.length) await s.setTags(request.ids, [target.id], []);
      } else if (request.fromSearch && request.query !== null) {
        await s.addSearchToFolder(target.id, request.query);
        s.pushToast("success", t("toast.searchSaved", { name: target.name }));
      } else if (request.ids.length) {
        await s.addToFolder(target.id, request.ids);
        s.pushToast("success", tn("toast.addedToFolder", request.ids.length, { name: target.name }));
      }
      close();
    } catch (err) {
      const message = errorMessage(err);
      setError(target ? t("dialog.createdNotApplied", { name: target.name, message }) : message);
      setBusy(false);
    }
  };

  let hint: string | null = null;
  if (request.kind === "new-folder" && request.fromSearch && request.query !== null) {
    hint = tn("dialog.searchHint", total, { query: request.query });
  } else if (request.ids.length) {
    hint = isTag ? tn("dialog.tagSelection", request.ids.length) : tn("dialog.folderSelection", request.ids.length);
  }

  return (
    <Modal title={isTag ? t("dialog.newTag") : t("dialog.newFolder")} onClose={close} testId="name-dialog">
      <form className="dlg-form" onSubmit={(e) => void submit(e)}>
        <label className="dlg-field">
          <span>{t("dialog.name")}</span>
          <input
            type="text"
            value={name}
            maxLength={60}
            autoComplete="off"
            spellCheck={false}
            readOnly={created !== null}
            onChange={(e) => {
              setName(e.target.value);
              setError(null);
            }}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? "dlg-error" : undefined}
            data-testid="name-input"
          />
        </label>
        {isTag && !created && (
          <div className="dlg-field">
            <span>{t("dialog.color")}</span>
            <ColorGrid value={color} onChange={setColor} label={t("dialog.color")} />
          </div>
        )}
        {hint && <p className="dlg-hint">{hint}</p>}
        {error && (
          <p id="dlg-error" className="dlg-error" role="alert">
            {error}
          </p>
        )}
        <div className="dlg-actions">
          <button type="button" className="btn" onClick={close}>
            {t("dialog.cancel")}
          </button>
          <button type="submit" className="btn btn-primary" disabled={!name.trim() || busy} data-testid="name-submit">
            {created ? t("dialog.retry") : t("dialog.create")}
          </button>
        </div>
      </form>
    </Modal>
  );
}

function ConfirmDelete({ request }: { request: Extract<DialogRequest, { kind: "confirm-delete" }> }) {
  const close = useStore((s) => s.closeDialog);
  const annotations = useStore((s) => s.annotations);
  const [busy, setBusy] = useState(false);
  const item =
    request.target === "tag"
      ? annotations?.tags.find((x) => x.id === request.id)
      : annotations?.folders.find((x) => x.id === request.id);
  if (!item) return null;
  const isTag = request.target === "tag";

  const confirm = async () => {
    setBusy(true);
    const s = useStore.getState();
    const ok = await s.guard((isTag ? s.deleteTag(item.id) : s.deleteFolder(item.id)).then(() => true));
    if (ok) s.pushToast("info", t(isTag ? "toast.tagDeleted" : "toast.folderDeleted", { name: item.name }));
    close();
  };

  return (
    <Modal
      title={t(isTag ? "dialog.deleteTag" : "dialog.deleteFolder", { name: item.name })}
      onClose={close}
      testId="confirm-dialog"
    >
      <p className="dlg-hint">{tn(isTag ? "dialog.deleteTagBody" : "dialog.deleteFolderBody", item.count)}</p>
      <div className="dlg-actions">
        <button type="button" className="btn" onClick={close} data-autofocus="">
          {t("dialog.cancel")}
        </button>
        <button type="button" className="btn btn-danger" disabled={busy} onClick={() => void confirm()} data-testid="confirm-delete">
          {t("dialog.delete")}
        </button>
      </div>
    </Modal>
  );
}

export function AnnotationDialogs() {
  const dialog = useStore((s) => s.dialog);
  if (!dialog) return null;
  if (dialog.kind === "confirm-delete") return <ConfirmDelete key={`${dialog.target}-${dialog.id}`} request={dialog} />;
  return <NameDialog key={dialog.kind} request={dialog} />;
}
