import { useEffect } from "react";
import { HelpDialog } from "./components/HelpDialog";
import { FolderOpenIcon, MailboxIcon, PaneIcon } from "./components/Icons";
import { MailboxState } from "./components/MailboxState";
import { MessageList } from "./components/MessageList";
import { MessageView } from "./components/MessageView";
import { SearchBar } from "./components/SearchBar";
import { Sidebar } from "./components/Sidebar";
import { Toasts } from "./components/Toasts";
import { Welcome } from "./components/Welcome";
import { isMac, t } from "./i18n";
import { focusSearchInput, isEditableTarget } from "./lib/focus";
import { connectBackendEvents, useStore } from "./store";
import "./App.css";

/** Raccourcis clavier globaux (voir HelpDialog). */
function useShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const s = useStore.getState();
      const mod = e.metaKey || e.ctrlKey;

      if (mod && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "o") {
        e.preventDefault();
        void s.pickAndOpen();
        return;
      }
      if (e.defaultPrevented || mod || e.altKey) return;

      if (e.key === "Escape") {
        if (s.helpOpen) s.setHelpOpen(false);
        else if (s.openId !== null && !isEditableTarget(e.target)) s.closeMessage();
        return;
      }
      if (s.helpOpen || isEditableTarget(e.target)) return;

      const onControl = e.target instanceof HTMLElement && e.target.closest("button, a, [role=menu], [role=dialog]") !== null;
      switch (e.key) {
        case "/":
          e.preventDefault();
          focusSearchInput();
          break;
        case "j":
        case "ArrowDown":
          e.preventDefault();
          void s.moveSelection(1);
          break;
        case "k":
        case "ArrowUp":
          e.preventDefault();
          void s.moveSelection(-1);
          break;
        case "Enter":
          if (!onControl && s.selectedId !== null) {
            e.preventDefault();
            s.openSelected();
          }
          break;
        case "?":
          s.setHelpOpen(true);
          break;
        default:
          break;
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

function MainPane() {
  const mailbox = useStore((s) => s.mailboxes.find((m) => m.id === s.activeMailboxId) ?? null);
  const readerVisible = useStore((s) => s.readerVisible);
  const openId = useStore((s) => s.openId);

  if (!mailbox) {
    return <section className="main" />;
  }
  // `stale` : le backend n'a pas d'index ouvert pour un fichier modifié (recherche impossible) :
  // on propose la réindexation au lieu d'une liste vide.
  if (mailbox.status !== "ready") {
    return (
      <section className="main">
        <MailboxState mailbox={mailbox} />
      </section>
    );
  }
  if (readerVisible) {
    return (
      <section className="main split">
        <MessageList />
        <MessageView />
      </section>
    );
  }
  return <section className="main">{openId !== null ? <MessageView /> : <MessageList />}</section>;
}

export default function App() {
  const initialized = useStore((s) => s.initialized);
  const hasMailboxes = useStore((s) => s.mailboxes.length > 0);
  const readerVisible = useStore((s) => s.readerVisible);
  const toggleReader = useStore((s) => s.toggleReader);
  const pickAndOpen = useStore((s) => s.pickAndOpen);

  useShortcuts();

  useEffect(() => {
    let off: (() => void) | null = null;
    let disposed = false;
    void (async () => {
      try {
        const unsubscribe = await connectBackendEvents();
        if (disposed) unsubscribe();
        else off = unsubscribe;
      } catch (e) {
        useStore.getState().reportError(e);
      }
      if (!disposed) await useStore.getState().init();
    })();
    return () => {
      disposed = true;
      off?.();
    };
  }, []);

  const shortcut = isMac() ? "⌘O" : "Ctrl+O";

  return (
    <div className="app">
      <header className="toolbar">
        <div className="brand">
          <span className="brand-mark" aria-hidden="true">
            <MailboxIcon size={15} />
          </span>
          {t("app.name")}
        </div>
        <div>{hasMailboxes && <SearchBar />}</div>
        <div className="toolbar-actions">
          {hasMailboxes && (
            <button
              type="button"
              className="icon-btn"
              aria-pressed={readerVisible}
              onClick={toggleReader}
              aria-label={readerVisible ? t("toolbar.hideReader") : t("toolbar.showReader")}
              title={readerVisible ? t("toolbar.hideReader") : t("toolbar.showReader")}
              data-testid="toggle-reader"
            >
              <PaneIcon />
            </button>
          )}
          <button
            type="button"
            className="btn"
            onClick={() => void pickAndOpen()}
            title={t("toolbar.openTitle", { shortcut })}
            data-testid="open-button"
          >
            <FolderOpenIcon />
            {t("toolbar.open")}
          </button>
        </div>
      </header>

      {!initialized ? (
        <div className="boot" aria-busy="true" />
      ) : hasMailboxes ? (
        <div className="workspace">
          <Sidebar />
          <div className="main-wrap">
            <MainPane />
          </div>
        </div>
      ) : (
        <Welcome />
      )}

      <Toasts />
      <HelpDialog />
    </div>
  );
}
