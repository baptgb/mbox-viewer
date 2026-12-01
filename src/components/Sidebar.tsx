import { useEffect, useRef, useState, type ReactNode } from "react";
import type { MailboxInfo } from "../api";
import { getLocale, t, tn } from "../i18n";
import { formatSize } from "../lib/format";
import { labelHue, sortLabels, systemLabel, type SystemLabel } from "../lib/labels";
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

function MailboxMenu({ state, mailbox, onClose }: { state: MenuState; mailbox: MailboxInfo; onClose(): void }) {
  const reindex = useStore((s) => s.reindexMailbox);
  const remove = useStore((s) => s.removeMailbox);
  const cancel = useStore((s) => s.cancelIndexing);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    ref.current?.querySelector<HTMLButtonElement>("button")?.focus();
    const onDown = (e: MouseEvent) => {
      if (ref.current && e.target instanceof Node && !ref.current.contains(e.target)) onClose();
    };
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [onClose]);

  const act = (fn: () => void) => () => {
    onClose();
    fn();
  };

  return (
    <div
      ref={ref}
      className="menu"
      role="menu"
      aria-label={t("sidebar.actions", { name: mailbox.name })}
      style={{ left: state.x, top: state.y }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          onClose();
        }
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          e.preventDefault();
          const buttons = Array.from(ref.current?.querySelectorAll<HTMLButtonElement>("button") ?? []);
          const i = buttons.findIndex((b) => b === document.activeElement);
          const next = buttons[(i + (e.key === "ArrowDown" ? 1 : buttons.length - 1)) % buttons.length];
          next?.focus();
        }
      }}
    >
      {mailbox.status === "indexing" ? (
        <button type="button" role="menuitem" onClick={act(() => void cancel(mailbox.id))}>
          {t("sidebar.cancel")}
        </button>
      ) : (
        mailbox.status !== "missing" && (
          <button type="button" role="menuitem" onClick={act(() => void reindex(mailbox.id))}>
            {t("sidebar.reindex")}
          </button>
        )
      )}
      <button type="button" role="menuitem" className="danger" onClick={act(() => void remove(mailbox.id))}>
        {t("sidebar.remove")}
      </button>
    </div>
  );
}

function MailboxStatusLine({ m }: { m: MailboxInfo }) {
  switch (m.status) {
    case "indexing": {
      const pct = percent(m);
      return (
        <span className="mb-progress">
          <span className="mb-progress-text">{t("sidebar.indexing", { percent: pct })}</span>
          <span
            className="mb-bar"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={pct}
            aria-label={t("sidebar.indexing", { percent: pct })}
          >
            <span style={{ width: `${pct}%` }} />
          </span>
        </span>
      );
    }
    case "missing":
    case "stale":
    case "error":
      return (
        <span className={`mb-status mb-status-${m.status}`} title={m.status_message ?? undefined}>
          <WarningIcon size={12} />
          {t(`sidebar.status.${m.status}`)}
        </span>
      );
    default:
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
  const labels = active?.status === "ready" ? sortLabels(active.labels) : [];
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

      <div className="sb-foot">
        <button type="button" className="sb-help" onClick={() => setHelpOpen(true)} data-testid="help-button">
          <HelpIcon />
          {t("sidebar.help")}
        </button>
      </div>

      {menu && menuMailbox && <MailboxMenu state={menu} mailbox={menuMailbox} onClose={() => setMenu(null)} />}
    </nav>
  );
}
