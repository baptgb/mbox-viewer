import { useEffect } from "react";
import { t } from "../i18n";
import { useStore, type Toast } from "../store";
import { CloseIcon } from "./Icons";
import "./Toasts.css";

const DURATION_MS: Record<Toast["kind"], number> = { info: 5000, success: 5000, error: 9000 };

function ToastItem({ toast }: { toast: Toast }) {
  const dismiss = useStore((s) => s.dismissToast);
  useEffect(() => {
    const timer = setTimeout(() => dismiss(toast.id), DURATION_MS[toast.kind]);
    return () => clearTimeout(timer);
  }, [toast.id, toast.kind, dismiss]);

  return (
    <li className={`toast toast-${toast.kind}`} role={toast.kind === "error" ? "alert" : "status"} data-testid="toast">
      <span className="toast-text">
        {toast.title && <strong>{toast.title}</strong>}
        <span>{toast.message}</span>
      </span>
      <button type="button" className="icon-btn" onClick={() => dismiss(toast.id)} aria-label={t("toast.dismiss")} title={t("toast.dismiss")}>
        <CloseIcon size={14} />
      </button>
    </li>
  );
}

export function Toasts() {
  const toasts = useStore((s) => s.toasts);
  return (
    <ul className="toasts" aria-live="polite">
      {toasts.map((toast) => (
        <ToastItem key={toast.id} toast={toast} />
      ))}
    </ul>
  );
}
