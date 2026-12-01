import { useCallback, useEffect, useMemo, useState } from "react";
import { getApi, type Address, type Attachment, type MessageDetail } from "../api";
import { getLocale, t, tn } from "../i18n";
import { safeFileName, visibleAttachments } from "../lib/attachments";
import { formatAddress, formatFullDate, formatListDate, formatSize } from "../lib/format";
import { decodeEntities, highlightText } from "../lib/highlight";
import { linkify } from "../lib/linkify";
import { useStore } from "../store";
import { Highlighted } from "./Highlighted";
import { HtmlBody } from "./HtmlBody";
import {
  ChevronDownIcon,
  ChevronUpIcon,
  CloseIcon,
  CodeIcon,
  DownloadIcon,
  ExternalIcon,
  FileIcon,
  ImageIcon,
  PaperclipIcon,
} from "./Icons";
import { LabelChips } from "./LabelChips";
import "./MessageView.css";

function AddressList({ list }: { list: readonly Address[] }) {
  return (
    <>
      {list.map((a, i) => {
        const name = a.name?.trim();
        const address = a.address?.trim();
        return (
          <span key={`${address ?? ""}-${i}`} className="addr">
            {name ? <span className="addr-name">{name}</span> : null}
            {address ? <span className="addr-email">{name ? ` <${address}>` : address}</span> : null}
            {i < list.length - 1 ? ", " : ""}
          </span>
        );
      })}
    </>
  );
}

function TextBody({ text, terms }: { text: string; terms: readonly string[] }) {
  const parts = useMemo(() => linkify(text), [text]);
  return (
    <div className="text-body" data-testid="message-text">
      {parts.map((p, i) =>
        p.kind === "link" ? (
          <a key={i} href={p.href} target="_blank" rel="noopener noreferrer">
            <Highlighted segments={highlightText(p.text, terms)} />
          </a>
        ) : (
          <Highlighted key={i} segments={highlightText(p.text, terms)} />
        ),
      )}
    </div>
  );
}

function Attachments({ detail, mailboxId }: { detail: MessageDetail; mailboxId: string }) {
  const reportError = useStore((s) => s.reportError);
  const pushToast = useStore((s) => s.pushToast);
  const list = visibleAttachments(detail);
  if (list.length === 0) return null;
  const locale = getLocale();
  const id = detail.summary.id;
  const displayName = (a: Attachment) => a.filename?.trim() || `${t("reader.attachment")} ${a.index + 1}`;

  const open = async (a: Attachment) => {
    try {
      await (await getApi()).openAttachment(mailboxId, id, a.index);
    } catch (e) {
      reportError(e);
    }
  };
  const save = async (a: Attachment) => {
    try {
      const api = await getApi();
      // Nom de base assaini : un nom venu de l'email ne doit pas choisir le dossier de destination.
      const name = safeFileName(a.filename, `${t("reader.attachment")} ${a.index + 1}`);
      const dest = await api.pickSavePath(name);
      if (!dest) return;
      await api.saveAttachment(mailboxId, id, a.index, dest);
      pushToast("success", t("reader.saved", { name }));
    } catch (e) {
      reportError(e);
    }
  };

  return (
    <section className="atts" aria-label={tn("reader.attachments", list.length)}>
      <h3 className="atts-title">
        <PaperclipIcon size={14} />
        {tn("reader.attachments", list.length)}
      </h3>
      <ul className="atts-list">
        {list.map((a) => {
          const name = displayName(a);
          return (
            <li key={a.index} className="att" data-testid="attachment">
              <span className="att-icon" aria-hidden="true">
                {a.mime_type.startsWith("image/") ? <ImageIcon /> : <FileIcon />}
              </span>
              <span className="att-text">
                <span className="att-name" title={name}>
                  {name}
                </span>
                <span className="att-size">{formatSize(a.size, locale)}</span>
              </span>
              <button type="button" className="icon-btn" onClick={() => void open(a)} aria-label={`${t("reader.open")} ${name}`} title={t("reader.open")}>
                <ExternalIcon />
              </button>
              <button type="button" className="icon-btn" onClick={() => void save(a)} aria-label={`${t("reader.save")} ${name}`} title={t("reader.save")}>
                <DownloadIcon />
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function Source({ mailboxId, id }: { mailboxId: string; id: number }) {
  const [raw, setRaw] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const text = await (await getApi()).getRawMessage(mailboxId, id);
        if (!cancelled) setRaw(text);
      } catch (e) {
        if (!cancelled) setError(typeof e === "object" && e && "message" in e ? String((e as { message: unknown }).message) : String(e));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [mailboxId, id]);
  if (error) return <p className="reader-error">{t("reader.error", { message: error })}</p>;
  if (raw === null) return <p className="reader-muted">{t("reader.sourceLoading")}</p>;
  return (
    <pre className="raw" data-testid="message-source">
      {raw}
    </pre>
  );
}

function Thread({ detail }: { detail: MessageDetail }) {
  const openMessage = useStore((s) => s.openMessage);
  if (detail.thread.length < 2) return null;
  const now = new Date();
  const locale = getLocale();
  return (
    <section className="thread" aria-label={t("reader.thread", { count: detail.thread.length })}>
      <h3 className="thread-title">{t("reader.thread", { count: detail.thread.length })}</h3>
      <ol className="thread-list">
        {detail.thread.map((m) => {
          const current = m.id === detail.summary.id;
          const from = m.from[0] ? formatAddress(m.from[0]) : t("list.unknownSender");
          return (
            <li key={m.id}>
              <button
                type="button"
                className={`thread-item${current ? " is-current" : ""}`}
                aria-current={current ? "true" : undefined}
                onClick={() => {
                  if (!current) void openMessage(m.id);
                }}
              >
                <span className="thread-from">{from}</span>
                <span className="thread-preview">{decodeEntities(m.preview)}</span>
                <time className="thread-date" title={formatFullDate(m.date, locale)}>
                  {formatListDate(m.date, now, locale)}
                </time>
              </button>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

/**
 * Au-delà de cette taille, le HTML n'est pas assaini automatiquement : DOMPurify travaille de
 * façon synchrone sur le thread de l'interface (≈ 0,3 s par Mo), l'application gèlerait.
 */
export const HTML_AUTO_RENDER_LIMIT = 5 * 1024 * 1024;

function MessageContent({ detail, mailboxId }: { detail: MessageDetail; mailboxId: string }) {
  const showRemoteDefault = useStore((s) => s.showRemoteImages);
  const setShowRemoteImages = useStore((s) => s.setShowRemoteImages);
  const terms = useStore((s) => s.highlightTerms);
  const [allowRemote, setAllowRemote] = useState(showRemoteDefault);
  const [blocked, setBlocked] = useState(0);
  const [showSource, setShowSource] = useState(false);
  const [forceHtml, setForceHtml] = useState(false);
  const onBlocked = useCallback((n: number) => setBlocked(n), []);
  const s = detail.summary;
  const locale = getLocale();
  const subject = s.subject.trim() || t("list.noSubject");
  const html = detail.html_body;
  const htmlTooLarge = !!html && html.length > HTML_AUTO_RENDER_LIMIT && !forceHtml;
  const renderHtml = !!html && !htmlTooLarge;

  const rows: Array<[string, readonly Address[]]> = [
    [t("reader.from"), s.from],
    [t("reader.to"), s.to],
    [t("reader.cc"), s.cc],
    [t("reader.bcc"), detail.bcc],
    [t("reader.replyTo"), detail.reply_to],
  ];

  return (
    <article className="reader-article">
      <header className="msg-head">
        <h1 className="msg-subject">
          <Highlighted segments={highlightText(subject, terms)} />
        </h1>
        <LabelChips labels={s.labels} max={8} />
        <dl className="msg-fields">
          {rows
            .filter(([, list]) => list.length > 0)
            .map(([label, list]) => (
              <div key={label} className="msg-field">
                <dt>{label}</dt>
                <dd>
                  <AddressList list={list} />
                </dd>
              </div>
            ))}
          <div className="msg-field">
            <dt>{t("reader.date")}</dt>
            <dd title={detail.date_raw ?? undefined}>{formatFullDate(s.date, locale) || detail.date_raw || ""}</dd>
          </div>
        </dl>
        <div className="msg-tools">
          <button type="button" className="btn btn-quiet" aria-pressed={showSource} onClick={() => setShowSource((v) => !v)} data-testid="toggle-source">
            <CodeIcon />
            {showSource ? t("reader.showMessage") : t("reader.showSource")}
          </button>
        </div>
      </header>

      <Attachments detail={detail} mailboxId={mailboxId} />

      {showSource ? (
        <Source mailboxId={mailboxId} id={s.id} />
      ) : (
        <>
          {htmlTooLarge && (
            <div className="remote-banner" role="status" data-testid="large-html-banner">
              <CodeIcon />
              <span>{t("reader.htmlTooLarge", { size: formatSize(html.length, locale) })}</span>
              <button type="button" className="btn" onClick={() => setForceHtml(true)} data-testid="show-large-html">
                {t("reader.showHtmlAnyway")}
              </button>
            </div>
          )}
          {renderHtml && !allowRemote && blocked > 0 && (
            <div className="remote-banner" role="status" data-testid="remote-images-banner">
              <ImageIcon />
              <span>{tn("reader.remoteBlocked", blocked)}</span>
              <button type="button" className="btn" onClick={() => setAllowRemote(true)} data-testid="show-images">
                {t("reader.showImages")}
              </button>
              <button
                type="button"
                className="btn btn-quiet"
                onClick={() => {
                  setShowRemoteImages(true);
                  setAllowRemote(true);
                }}
              >
                {t("reader.alwaysShowImages")}
              </button>
            </div>
          )}
          <div className="msg-body">
            {renderHtml ? (
              <HtmlBody html={html} inlineImages={detail.inline_images} allowRemote={allowRemote} onBlocked={onBlocked} />
            ) : detail.text_body?.trim() ? (
              <TextBody text={detail.text_body} terms={terms} />
            ) : (
              <p className="reader-muted">{t("reader.noBody")}</p>
            )}
          </div>
        </>
      )}

      <Thread detail={detail} />
    </article>
  );
}

export function MessageView() {
  const detail = useStore((s) => s.detail);
  const status = useStore((s) => s.detailStatus);
  const error = useStore((s) => s.detailError);
  const openId = useStore((s) => s.openId);
  const results = useStore((s) => s.results);
  const total = useStore((s) => s.total);
  const mailboxId = useStore((s) => s.activeMailboxId);
  const closeMessage = useStore((s) => s.closeMessage);
  const openMessage = useStore((s) => s.openMessage);
  const loadMore = useStore((s) => s.loadMore);

  if (openId === null || status === "idle" || !mailboxId) {
    return (
      <section className="reader reader-placeholder" aria-label={t("reader.label")} data-testid="reader-empty">
        <p>{t("reader.empty")}</p>
      </section>
    );
  }

  const index = results.findIndex((m) => m.id === openId);
  const prev = index > 0 ? results[index - 1] : undefined;
  const hasNext = index >= 0 && (index < results.length - 1 || results.length < total);
  const goNext = async () => {
    if (index >= results.length - 1) await loadMore();
    const next = useStore.getState().results[index + 1];
    if (next) await openMessage(next.id);
  };

  return (
    <section className="reader" aria-label={t("reader.label")} data-testid="message-view" aria-busy={status === "loading"}>
      <div className="reader-bar">
        <button type="button" className="icon-btn" onClick={closeMessage} aria-label={t("reader.close")} title={t("reader.close")} data-testid="close-message">
          <CloseIcon />
        </button>
        <span className="reader-bar-spacer" />
        <button
          type="button"
          className="icon-btn"
          disabled={!prev}
          onClick={() => prev && void openMessage(prev.id)}
          aria-label={t("reader.prev")}
          title={t("reader.prev")}
        >
          <ChevronUpIcon />
        </button>
        <button type="button" className="icon-btn" disabled={!hasNext} onClick={() => void goNext()} aria-label={t("reader.next")} title={t("reader.next")}>
          <ChevronDownIcon />
        </button>
      </div>
      <div className="reader-scroll">
        {status === "error" ? (
          <p className="reader-error" role="alert">
            {t("reader.error", { message: error ?? "" })}
          </p>
        ) : detail && detail.summary.id === openId ? (
          <MessageContent key={openId} detail={detail} mailboxId={mailboxId} />
        ) : (
          <p className="reader-muted">{t("reader.loading")}</p>
        )}
      </div>
    </section>
  );
}
