import { useEffect, useState } from "react";
import { getApi } from "../api";
import { t } from "../i18n";
import { useStore } from "../store";
import { FolderOpenIcon, MailboxIcon } from "./Icons";
import "./Welcome.css";

function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export function Welcome() {
  const pickAndOpen = useStore((s) => s.pickAndOpen);
  const openMailbox = useStore((s) => s.openMailbox);
  const recent = useStore((s) => s.recentPaths);
  const [dragging, setDragging] = useState(false);

  // Survol par des fichiers : événements natifs (Tauri intercepte le glisser-déposer de fichiers,
  // la page ne reçoit pas dragenter/dragleave). Le dépôt lui-même est géré par connectBackendEvents.
  useEffect(() => {
    let off: (() => void) | null = null;
    let disposed = false;
    void (async () => {
      try {
        const unsubscribe = await (await getApi()).onDragHover(setDragging);
        if (disposed) unsubscribe();
        else off = unsubscribe;
      } catch {
        // pas de retour visuel : le dépôt fonctionne quand même
      }
    })();
    return () => {
      disposed = true;
      off?.();
    };
  }, []);

  return (
    <main className="welcome" data-testid="welcome">
      <div className={`welcome-drop${dragging ? " is-dragging" : ""}`} data-testid="welcome-drop">
        <div className="welcome-art" aria-hidden="true">
          <span className="welcome-env welcome-env-1" />
          <span className="welcome-env welcome-env-2" />
          <span className="welcome-env welcome-env-3">
            <MailboxIcon size={30} />
          </span>
        </div>
        <h1>{t("welcome.title")}</h1>
        <p className="welcome-body">{t("welcome.body")}</p>
        <button type="button" className="btn btn-primary welcome-btn" onClick={() => void pickAndOpen()} data-testid="welcome-open">
          <FolderOpenIcon />
          {t("welcome.open")}
        </button>
        <p className="welcome-drop-hint">{t("welcome.drop")}</p>
      </div>

      {recent.length > 0 && (
        <section className="welcome-recent" aria-labelledby="welcome-recent-title">
          <h2 id="welcome-recent-title">{t("welcome.recent")}</h2>
          <ul>
            {recent.map((p) => (
              <li key={p}>
                <button type="button" onClick={() => void openMailbox(p)} title={p} data-testid="recent-file">
                  <MailboxIcon />
                  <span className="welcome-recent-name">{fileName(p)}</span>
                  <span className="welcome-recent-path">{p}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      <p className="welcome-privacy">{t("welcome.privacy")}</p>
    </main>
  );
}
