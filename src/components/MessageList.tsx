import { useVirtualizer } from "@tanstack/react-virtual";
import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { MessageSummary, SortOrder } from "../api";
import { getLocale, t, tn } from "../i18n";
import { formatAddress, formatAddressList, formatFullDate, formatListDate, formatSize } from "../lib/format";
import { decodeEntities, highlightText, parseSnippet } from "../lib/highlight";
import { hasSystemLabel } from "../lib/labels";
import { useStore } from "../store";
import { Highlighted } from "./Highlighted";
import { PaperclipIcon, StarIcon } from "./Icons";
import { LabelChips } from "./LabelChips";
import { SearchWarnings } from "./SearchBar";
import "./MessageList.css";

export const ROW_HEIGHT = 62;

function senderText(m: MessageSummary): string {
  if (hasSystemLabel(m.labels, "sent") || hasSystemLabel(m.labels, "drafts")) {
    const names = formatAddressList(m.to);
    if (names) return t("list.to", { names });
  }
  const from = m.from[0];
  return (from && formatAddress(from)) || t("list.unknownSender");
}

interface RowProps {
  m: MessageSummary;
  selected: boolean;
  opened: boolean;
  terms: readonly string[];
  now: Date;
  locale: string;
  start: number;
  onPick(id: number): void;
  onOpen(id: number): void;
}

const Row = memo(function Row({ m, selected, opened, terms, now, locale, start, onPick, onOpen }: RowProps) {
  const unread = hasSystemLabel(m.labels, "unread");
  const starred = hasSystemLabel(m.labels, "starred");
  const subject = m.subject.trim() || t("list.noSubject");
  const subjectSegs = useMemo(() => highlightText(subject, terms), [subject, terms]);
  const excerpt = useMemo(
    // `preview` est échappé HTML (contrat) : décodé avant surlignage
    () => (m.snippet ? parseSnippet(m.snippet) : highlightText(decodeEntities(m.preview), terms)),
    [m.snippet, m.preview, terms],
  );
  const sender = senderText(m);
  const senderSegs = useMemo(() => highlightText(sender, terms), [sender, terms]);
  const cls = ["row", unread && "is-unread", selected && "is-selected", opened && "is-open"].filter(Boolean).join(" ");

  return (
    <div
      id={`msg-${m.id}`}
      role="option"
      aria-selected={selected}
      data-testid="message-row"
      data-id={m.id}
      className={cls}
      style={{ transform: `translateY(${start}px)`, height: ROW_HEIGHT }}
      onClick={() => onPick(m.id)}
      onDoubleClick={() => onOpen(m.id)}
    >
      <div className="row-line">
        <span className="row-flag" aria-hidden="true">
          {starred ? <StarIcon size={13} filled className="row-star" /> : unread ? <span className="row-dot" /> : null}
        </span>
        <span className="row-from" title={sender}>
          <Highlighted segments={senderSegs} />
        </span>
        <span className="row-meta">
          {m.has_attachment && (
            <span className="row-clip" title={tn("list.attachments", m.attachment_count)}>
              <PaperclipIcon size={13} />
              <span className="visually-hidden">{tn("list.attachments", m.attachment_count)}</span>
            </span>
          )}
          <span className="row-size">{formatSize(m.size, locale)}</span>
          <time
            className="row-date"
            dateTime={m.date !== null ? new Date(m.date * 1000).toISOString() : undefined}
            title={formatFullDate(m.date, locale)}
          >
            {formatListDate(m.date, now, locale)}
          </time>
        </span>
      </div>
      <div className="row-line row-line-2">
        <span className="row-flag" />
        <span className="row-text">
          <LabelChips labels={m.labels} />
          <span className="row-subject">
            <Highlighted segments={subjectSegs} />
          </span>
          {excerpt.length > 0 && (
            <span className="row-snippet">
              <span className="row-sep"> — </span>
              <Highlighted segments={excerpt} />
            </span>
          )}
        </span>
      </div>
    </div>
  );
});

function ListHeader() {
  const total = useStore((s) => s.total);
  const activeQuery = useStore((s) => s.activeQuery);
  const tookMs = useStore((s) => s.tookMs);
  const status = useStore((s) => s.searchStatus);
  const sort = useStore((s) => s.sort);
  const setSort = useStore((s) => s.setSort);

  return (
    <div className="list-head">
      <span className="list-count" data-testid="result-count" aria-live="polite">
        {status === "ready" || status === "loading"
          ? activeQuery
            ? tn("list.results", total)
            : tn("list.messages", total)
          : ""}
      </span>
      {status === "ready" && <span className="list-took">{t("list.took", { ms: tookMs })}</span>}
      <label className="list-sort">
        <span>{t("list.sort")}</span>
        <select value={sort} onChange={(e) => setSort(e.target.value as SortOrder)} data-testid="sort-select">
          <option value="date_desc">{t("sort.date_desc")}</option>
          <option value="date_asc">{t("sort.date_asc")}</option>
          <option value="relevance">{t("sort.relevance")}</option>
        </select>
      </label>
    </div>
  );
}

/**
 * Position de défilement mémorisée hors du composant : la liste est démontée quand un message
 * s'ouvre en plein écran (volet de lecture masqué) et doit retrouver sa position à la fermeture.
 * Clé = mailbox + recherche : une nouvelle recherche repart du haut.
 */
let scrollMemory: { key: string; top: number } | null = null;

export function MessageList() {
  const results = useStore((s) => s.results);
  const total = useStore((s) => s.total);
  const status = useStore((s) => s.searchStatus);
  const error = useStore((s) => s.searchError);
  const loadingMore = useStore((s) => s.loadingMore);
  const selectedId = useStore((s) => s.selectedId);
  const openId = useStore((s) => s.openId);
  const terms = useStore((s) => s.highlightTerms);
  const activeQuery = useStore((s) => s.activeQuery);
  const select = useStore((s) => s.select);
  const openMessage = useStore((s) => s.openMessage);
  const loadMore = useStore((s) => s.loadMore);
  const runSearch = useStore((s) => s.runSearch);
  const searchGen = useStore((s) => s.searchGen);
  const mailboxId = useStore((s) => s.activeMailboxId);
  const memoryKey = `${mailboxId ?? ""}#${searchGen}`;

  const scrollRef = useRef<HTMLDivElement>(null);
  const [restore] = useState(() => (scrollMemory && scrollMemory.key === memoryKey ? scrollMemory : null));
  const virtualizer = useVirtualizer({
    count: results.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
    initialOffset: restore?.top ?? 0,
  });
  const virtualItems = virtualizer.getVirtualItems();
  const lastIndex = virtualItems.length ? (virtualItems[virtualItems.length - 1]?.index ?? -1) : -1;

  // Défilement infini : charge la page suivante à l'approche de la fin.
  useEffect(() => {
    if (lastIndex >= 0 && lastIndex >= results.length - 10 && results.length < total) void loadMore();
  }, [lastIndex, results.length, total, loadMore]);

  // Remontage (volet de lecture masqué, message refermé) : position de défilement restaurée.
  const restoredRef = useRef(false);
  useLayoutEffect(() => {
    if (restoredRef.current || !scrollRef.current) return;
    restoredRef.current = true;
    if (restore && restore.key === memoryKey && restore.top > 0) virtualizer.scrollToOffset(restore.top);
  });

  // Garde la sélection visible quand ELLE change (navigation clavier, page suivante chargée
  // par moveSelection) — pas quand des pages s'ajoutent pendant que l'utilisateur fait défiler.
  const lastScrolledId = useRef<number | null>(null);
  useEffect(() => {
    if (selectedId === null) {
      lastScrolledId.current = null;
      return;
    }
    if (selectedId === lastScrolledId.current) return;
    const index = results.findIndex((m) => m.id === selectedId);
    if (index < 0) return;
    lastScrolledId.current = selectedId;
    const el = scrollRef.current;
    const top = index * ROW_HEIGHT;
    if (el && top >= el.scrollTop && top + ROW_HEIGHT <= el.scrollTop + el.clientHeight) return;
    virtualizer.scrollToIndex(index, { align: "auto" });
  }, [selectedId, results, virtualizer]);

  // Nouvelle recherche (y compris tri modifié ou même requête relancée) → retour en haut.
  const searchGenRef = useRef(searchGen);
  useEffect(() => {
    if (searchGenRef.current === searchGen) return;
    searchGenRef.current = searchGen;
    if (scrollRef.current) virtualizer.scrollToOffset(0);
  }, [searchGen, virtualizer]);

  // « maintenant » est recalculé à chaque nouveau jeu de résultats (dates relatives).
  const now = useMemo(() => new Date(), [results]);
  const locale = getLocale();

  let body: React.ReactNode;
  if (status === "error") {
    body = (
      <div className="list-state" role="alert">
        <p>{t("list.error", { message: error ?? "" })}</p>
        <button type="button" className="btn" onClick={() => void runSearch()}>
          {t("list.retry")}
        </button>
      </div>
    );
  } else if ((status === "loading" || status === "idle") && results.length === 0) {
    body = (
      <div className="list-state list-loading" aria-busy="true">
        <p>{t("list.loading")}</p>
      </div>
    );
  } else if (status === "ready" && results.length === 0) {
    body = (
      <div className="list-state" data-testid="empty-results">
        <p className="list-empty-title">{activeQuery ? t("list.empty") : t("list.emptyMailbox")}</p>
        {activeQuery && <p className="list-empty-hint">{t("list.emptyHint")}</p>}
      </div>
    );
  } else {
    body = (
      <div
        ref={scrollRef}
        className={`list-scroll${status === "loading" ? " is-stale" : ""}`}
        role="listbox"
        tabIndex={0}
        aria-label={t("list.label")}
        aria-activedescendant={selectedId !== null ? `msg-${selectedId}` : undefined}
        aria-busy={status === "loading" || loadingMore}
        data-testid="message-list"
        onScroll={(e) => {
          scrollMemory = { key: memoryKey, top: e.currentTarget.scrollTop };
        }}
      >
        <div className="list-inner" style={{ height: virtualizer.getTotalSize() + (loadingMore ? 36 : 0) }}>
          {virtualItems.map((vi) => {
            const m = results[vi.index];
            if (!m) return null;
            return (
              <Row
                key={m.id}
                m={m}
                selected={m.id === selectedId}
                opened={m.id === openId}
                terms={terms}
                now={now}
                locale={locale}
                start={vi.start}
                onPick={select}
                onOpen={openMessage}
              />
            );
          })}
          {loadingMore && (
            <div className="list-more" style={{ transform: `translateY(${virtualizer.getTotalSize()}px)` }}>
              {t("list.loadingMore")}
            </div>
          )}
        </div>
      </div>
    );
  }

  return (
    <section className="list" aria-label={t("list.label")}>
      <ListHeader />
      <SearchWarnings />
      {body}
    </section>
  );
}
