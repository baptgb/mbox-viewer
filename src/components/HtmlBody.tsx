import { useEffect, useMemo, useRef, useState } from "react";
import type { InlineImage } from "../api";
import { t } from "../i18n";
import { buildSrcDoc, sanitizeEmailHtml } from "../lib/sanitize";

interface Props {
  html: string;
  inlineImages: readonly InlineImage[];
  allowRemote: boolean;
  onBlocked(count: number): void;
}

const MAX_HEIGHT = 60_000;

/**
 * Corps HTML assaini (DOMPurify) rendu dans une iframe sandbox SANS `allow-scripts`.
 * `allow-same-origin` sert uniquement à mesurer la hauteur du contenu depuis la page parente
 * (aucun script ne peut s'exécuter dans l'iframe : DOMPurify + CSP `script-src 'none'` + sandbox).
 */
export function HtmlBody({ html, inlineImages, allowRemote, onBlocked }: Props) {
  const sanitized = useMemo(() => sanitizeEmailHtml(html, { inlineImages, allowRemote }), [html, inlineImages, allowRemote]);
  const srcDoc = useMemo(() => buildSrcDoc(sanitized.html, { allowRemote }), [sanitized.html, allowRemote]);
  const frameRef = useRef<HTMLIFrameElement>(null);
  const cleanupRef = useRef<(() => void) | null>(null);
  const [height, setHeight] = useState(240);

  useEffect(() => {
    onBlocked(sanitized.blockedRemote);
  }, [sanitized.blockedRemote, onBlocked]);

  useEffect(
    () => () => {
      cleanupRef.current?.();
      cleanupRef.current = null;
    },
    [],
  );

  const onLoad = () => {
    cleanupRef.current?.();
    cleanupRef.current = null;
    const doc = frameRef.current?.contentDocument;
    if (!doc?.documentElement) return;
    const measure = () => {
      const h = Math.max(doc.documentElement.scrollHeight, doc.body?.scrollHeight ?? 0);
      if (h > 0) setHeight(Math.min(h + 4, MAX_HEIGHT));
    };
    measure();
    const images = Array.from(doc.images);
    for (const img of images) img.addEventListener("load", measure);
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined" && doc.body) {
      ro = new ResizeObserver(measure);
      ro.observe(doc.body);
    }
    cleanupRef.current = () => {
      ro?.disconnect();
      for (const img of images) img.removeEventListener("load", measure);
    };
  };

  return (
    <iframe
      ref={frameRef}
      className="html-body"
      title={t("reader.htmlTitle")}
      sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
      referrerPolicy="no-referrer"
      srcDoc={srcDoc}
      onLoad={onLoad}
      style={{ height }}
      data-testid="message-html"
    />
  );
}
