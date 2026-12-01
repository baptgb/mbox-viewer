// Dialogues de la couche d'annotations : nouveau tag, nouveau dossier, confirmation de suppression.

import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { t, tn } from "../i18n";
import { nextTagColor } from "../lib/annotations";
import { toAppError } from "../lib/errors";
import { useStore, type DialogRequest } from "../store";
import { ColorGrid } from "./ColorGrid";
import "./Annotations.css";

function Modal({ title, onClose, children, testId }: { title: string; onClose(): void; children: ReactNode; testId: string }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const previous = document.activeElement;
    const first = ref.current?.querySelector<HTMLElement>("input, [data-autofocus]");
    first?.focus();
    return () => {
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
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") {
            e.preventDefault();
            onClose();
          }
        }}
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

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!name.trim() || busy) return;
    setBusy(true);
    setError(null);
    const s = useStore.getState();
    try {
      if (request.kind === "new-tag") {
        const tag = await s.createTag(name, color);
        if (request.ids.length) await s.setTags(request.ids, [tag.id], []);
      } else {
        const folder = await s.createFolder(name, request.fromSearch ? request.query : null);
        if (request.fromSearch && request.query !== null) {
          await s.addSearchToFolder(folder.id, request.query);
          s.pushToast("success", t("toast.searchSaved", { name: folder.name }));
        } else if (request.ids.length) {
          await s.addToFolder(folder.id, request.ids);
          s.pushToast("success", tn("toast.addedToFolder", request.ids.length, { name: folder.name }));
        }
      }
      close();
    } catch (err) {
      setError(toAppError(err).message);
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
            onChange={(e) => {
              setName(e.target.value);
              setError(null);
            }}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? "dlg-error" : undefined}
            data-testid="name-input"
          />
        </label>
        {isTag && (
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
            {t("dialog.create")}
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
