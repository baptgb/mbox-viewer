import { useState, type ReactNode } from "react";
import type { IndexingProgress, MailboxInfo } from "../api";
import { getLocale, t, tn } from "../i18n";
import { formatSize } from "../lib/format";
import { labelHue, sidebarLabels, systemLabel, type SystemLabel } from "../lib/labels";
import { staleReason } from "../lib/mailbox";
import { addTermToQuery, labelTerm, splitTerms } from "../lib/query";
import { useStore } from "../store";
import {
  DraftIcon,
  HelpIcon,
  ImportantIcon,
  InboxIcon,
  MailboxIcon,
  MoreIcon,
  PlusIcon,
  SendIcon,
  StarIcon,
  TagIcon,
  WarningIcon,
} from "./Icons";
import { ContextMenu, type MenuEntry } from "./ContextMenu";
import { SidebarAnnotations } from "./SidebarAnnotations";
import "./Sidebar.css";

const SYSTEM_ICONS: Partial<Record<SystemLabel, ReactNode>> = {
  inbox: <InboxIcon />,
  starred: <StarIcon />,
  important: <ImportantIcon />,
  sent: <SendIcon />,
  drafts: <DraftIcon />,
};

function percent(m: MailboxInfo): number {
  const p = m.progress;
  if (!p || p.total_bytes <= 0) return 0;
  return Math.max(0, Math.min(100, Math.round((p.bytes_read / p.total_bytes) * 100)));
}

interface MenuState {
  id: string;
  x: number;
  y: number;
}

function mailboxMenuEntries(mailbox: MailboxInfo): MenuEntry[] {
  const s = useStore.getState();
  const entries: MenuEntry[] = [];
  if (mailbox.status === "indexing" || (mailbox.progress && isRunning(mailbox.progress))) {
    entries.push({ type: "item", key: "cancel", label: t("sidebar.cancel"), onSelect: () => void s.cancelIndexing(mailbox.id) });
  } else if (mailbox.status !== "missing") {
    entries.push({ type: "item", key: "reindex", label: t("sidebar.reindex"), onSelect: () => void s.reindexMailbox(mailbox.id) });
  }
  entries.push({ type: "item", key: "remove", label: t("sidebar.remove"), danger: true, onSelect: () => void s.removeMailbox(mailbox.id) });
  return entries;
}

/** Progression d'une (ré)indexation encore en cours. */
function isRunning(p: IndexingProgress): boolean {
  return p.phase !== "done" && p.phase !== "cancelled" && p.phase !== "failed";
}

/** Phase « en attente » (file d'indexation côté backend). */
function isQueued(p: IndexingProgress | null): boolean {
  return p?.phase === "queued";
}

function ProgressLine({ label, pct }: { label: string; pct: number }) {
  return (
    <span className="mb-progress">
      <span className="mb-progress-text">{label}</span>
      <span className="mb-bar" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} aria-label={label}>
        <span style={{ width: `${pct}%` }} />
      </span>
    </span>
  );
}

function MailboxStatusLine({ m }: { m: MailboxInfo }) {
  switch (m.status) {
    case "indexing": {
      if (isQueued(m.progress)) {
        return (
          <span className="mb-meta mb-queued" data-testid="mailbox-queued">
            {t("sidebar.queued")}
          </span>
        );
      }
      const pct = percent(m);
      return <ProgressLine label={t("sidebar.indexing", { percent: pct })} pct={pct} />;
    }
    case "missing":
    case "stale":
    case "error": {
      // `stale` : fichier modifié, ou index à reconstruire alors que le fichier n'a pas changé
      const reason = staleReason(m);
      return (
        <span className={`mb-status mb-status-${m.status}`} title={m.status_message ?? undefined}>
          <WarningIcon size={12} />
          {reason !== null && reason !== "modified" ? t("sidebar.status.rebuild") : t(`sidebar.status.${m.status}`)}
        </span>
      );
    }
    default:
      // réindexation d'un fichier inchangé : la mailbox reste consultable, progression affichée
      if (m.progress && isQueued(m.progress)) {
        return (
          <span className="mb-meta mb-queued" data-testid="mailbox-queued">
            {t("sidebar.queued")}
          </span>
        );
      }
      if (m.progress && isRunning(m.progress)) {
        const pct = percent(m);
        return <ProgressLine label={t("sidebar.reindexing", { percent: pct })} pct={pct} />;
      }
      return (
        <span className="mb-meta">
          {tn("sidebar.messages", m.message_count)}
          <span className="mb-size">{formatSize(m.size_bytes, getLocale())}</span>
        </span>
      );
  }
}

export function Sidebar() {
  const mailboxes = useStore((s) => s.mailboxes);
  const activeId = useStore((s) => s.activeMailboxId);
  const selectMailbox = useStore((s) => s.selectMailbox);
  const pickAndOpen = useStore((s) => s.pickAndOpen);
  const activeQuery = useStore((s) => s.activeQuery);
  const runSearch = useStore((s) => s.runSearch);
  const addHistory = useStore((s) => s.addHistory);
  const setHelpOpen = useStore((s) => s.setHelpOpen);
  const [menu, setMenu] = useState<MenuState | null>(null);

  const active = mailboxes.find((m) => m.id === activeId) ?? null;
  const labels = active?.status === "ready" ? sidebarLabels(active.labels) : [];
  const terms = new Set(splitTerms(activeQuery));
  const menuMailbox = menu ? mailboxes.find((m) => m.id === menu.id) : undefined;

  const openMenu = (id: string, x: number, y: number) => setMenu({ id, x, y });

  const applyLabel = (label: string) => {
    const term = labelTerm(label);
    const q = addTermToQuery(activeQuery, term);
    addHistory(q);
    void runSearch(q);
  };

  return (
    <nav className="sidebar" aria-label={t("sidebar.mailboxes")}>
      <div className="sb-section-head">
        <h2>{t("sidebar.mailboxes")}</h2>
        <button
          type="button"
          className="icon-btn"
          onClick={() => void pickAndOpen()}
          aria-label={t("sidebar.add")}
          title={t("sidebar.add")}
        >
          <PlusIcon />
        </button>
      </div>
      <ul className="sb-list">
        {mailboxes.map((m) => (
          <li key={m.id} className={`mb-item${m.id === activeId ? " is-active" : ""}`}>
            <button
              type="button"
              className="mb-main"
              data-testid="sidebar-mailbox"
              data-status={m.status}
              aria-current={m.id === activeId ? "true" : undefined}
              title={m.path}
              onClick={() => {
                if (m.id === activeId) {
                  if (activeQuery) void runSearch("");
                } else selectMailbox(m.id);
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                openMenu(m.id, e.clientX, e.clientY);
              }}
            >
              <MailboxIcon className="mb-icon" />
              <span className="mb-text">
                <span className="mb-name">{m.name}</span>
                <MailboxStatusLine m={m} />
              </span>
            </button>
            <button
              type="button"
              className="icon-btn mb-more"
              aria-label={t("sidebar.actions", { name: m.name })}
              title={t("sidebar.actions", { name: m.name })}
              aria-haspopup="menu"
              aria-expanded={menu?.id === m.id}
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                openMenu(m.id, r.left, r.bottom + 4);
              }}
            >
              <MoreIcon />
            </button>
          </li>
        ))}
      </ul>

      {labels.length > 0 && (
        <>
          <div className="sb-section-head">
            <h2>{t("sidebar.labels")}</h2>
          </div>
          <ul className="sb-list sb-labels">
            {labels.map(({ label, count }) => {
              const sys = systemLabel(label);
              const selected = terms.has(labelTerm(label));
              return (
                <li key={label}>
                  <button
                    type="button"
                    className={`lb-item${selected ? " is-active" : ""}`}
                    aria-pressed={selected}
                    data-testid="sidebar-label"
                    data-label={label}
                    title={t("sidebar.labelFilter", { label })}
                    onClick={() => applyLabel(label)}
                  >
                    <span className="lb-icon" aria-hidden="true">
                      {sys && SYSTEM_ICONS[sys] ? (
                        SYSTEM_ICONS[sys]
                      ) : (
                        <TagIcon style={{ color: `hsl(${labelHue(label)} 55% 50%)` }} />
                      )}
                    </span>
                    <span className="lb-name">{label}</span>
                    <span className="lb-count">{count}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        </>
      )}

      {active?.status === "ready" && <SidebarAnnotations />}

      <div className="sb-foot">
        <button type="button" className="sb-help" onClick={() => setHelpOpen(true)} data-testid="help-button">
          <HelpIcon />
          {t("sidebar.help")}
        </button>
      </div>

      {menu && menuMailbox && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          label={t("sidebar.actions", { name: menuMailbox.name })}
          entries={mailboxMenuEntries(menuMailbox)}
          onClose={() => setMenu(null)}
          testId="mailbox-menu"
        />
      )}
    </nav>
  );
}
