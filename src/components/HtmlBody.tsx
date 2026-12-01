import { useEffect, useMemo, useRef, useState } from "react";
import type { InlineImage } from "../api";
import { t } from "../i18n";
import { createHeightTracker, measureContentHeight } from "../lib/autoHeight";
import { buildSrcDoc, sanitizeEmailHtml } from "../lib/sanitize";
import { useStore } from "../store";

interface Props {
  html: string;
  inlineImages: readonly InlineImage[];
  allowRemote: boolean;
  onBlocked(count: number): void;
}

const INITIAL_HEIGHT = 240;
const MAX_HEIGHT = 60_000;

/** Lien (`a[href]`, `area[href]`) visé par un clic, y compris quand la cible est un nœud texte. */
function linkFromEvent(e: Event): Element | null {
  for (const target of e.composedPath()) {
    // l'iframe a son propre royaume JS : pas d'`instanceof Element` ici
    const node = target as Node;
    if (node.nodeType !== 1) continue;
    const el = node as Element;
    if ((el.localName === "a" || el.localName === "area") && el.hasAttribute("href")) return el;
  }
  return null;
}

/**
 * Corps HTML assaini (DOMPurify) rendu dans une iframe sandbox SANS `allow-scripts` : aucun script
 * ne peut s'exécuter dans l'iframe (DOMPurify + CSP `script-src 'none'` + sandbox).
 *
 * - `allow-same-origin` : la page parente mesure le contenu et pose ses écouteurs dans l'iframe.
 * - Liens : http(s) ouverts dans le navigateur par défaut, `mailto:` → adresse copiée (archive en
 *   lecture seule), autres schémas refusés avec un toast ; jamais de navigation dans l'iframe. Chromium (WebView2, mode navigateur) exécute les écouteurs posés par la
 *   page parente : le clic est intercepté ici. WebKit (WKWebView, macOS) ne les exécute PAS dans
 *   un document sans scripts : le lien (`target=_blank`, `<base target>`) produit alors une demande
 *   de nouvelle fenêtre, d'où `allow-popups` (sans `allow-popups-to-escape-sandbox`), que le
 *   backend doit traiter (`on_new_window` : ouvrir l'URL filtrée avec l'opener, refuser la fenêtre).
 * - Même limite WebKit pour le relais des raccourcis clavier pressés dans l'iframe.
 */
export function HtmlBody({ html, inlineImages, allowRemote, onBlocked }: Props) {
  const sanitized = useMemo(() => sanitizeEmailHtml(html, { inlineImages, allowRemote }), [html, inlineImages, allowRemote]);
  const srcDoc = useMemo(() => buildSrcDoc(sanitized.html, { allowRemote }), [sanitized.html, allowRemote]);
  const frameRef = useRef<HTMLIFrameElement>(null);
  const cleanupRef = useRef<(() => void) | null>(null);
  const [tracker] = useState(() => createHeightTracker(INITIAL_HEIGHT, MAX_HEIGHT));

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
    const frame = frameRef.current;
    const doc = frame?.contentDocument;
    if (!frame || !doc?.documentElement) return;

    // Hauteur : suit le contenu sans boucler sur un contenu qui dépend du viewport (100vh…).
    tracker.reset();
    const measure = (fromObserver: boolean) => {
      const next = tracker.next(measureContentHeight(doc), fromObserver);
      if (next !== null) frame.style.height = `${next}px`;
    };
    const onImageLoad = () => measure(false);
    measure(false);
    const images = Array.from(doc.images);
    for (const img of images) img.addEventListener("load", onImageLoad);
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined" && doc.body) {
      ro = new ResizeObserver(() => measure(true));
      ro.observe(doc.body);
    }

    // Liens : l'iframe ne doit jamais naviguer elle-même ni ouvrir de fenêtre (Tauri refuse les
    // nouvelles fenêtres par défaut) ; on ouvre l'URL filtrée avec l'API.
    const onLinkClick = (e: MouseEvent) => {
      if (e.type === "auxclick" && e.button !== 1) return;
      const link = linkFromEvent(e);
      if (!link) return;
      e.preventDefault();
      // Attribut brut, pas `.href` : une URL relative ou une ancre serait résolue contre l'URL de
      // l'application (http://tauri.localhost/ sous Windows) et ouverte dans le navigateur.
      void useStore.getState().openLink(link.getAttribute("href"));
    };
    // Liens mailto: : le clic copie l'adresse, l'infobulle l'annonce.
    for (const a of Array.from(doc.querySelectorAll("a[href]"))) {
      if (/^\s*mailto:/i.test(a.getAttribute("href") ?? "")) a.setAttribute("title", t("reader.mailtoHint"));
    }
    doc.addEventListener("click", onLinkClick);
    doc.addEventListener("auxclick", onLinkClick);

    // Raccourcis : les touches pressées dans l'iframe ne remontent pas à la fenêtre parente.
    const onKeyDown = (e: KeyboardEvent) => {
      // Entrée sur un lien focalisé de l'email : laisser l'activation du lien (→ onLinkClick)
      const target = e.target as Element | null;
      if (e.key === "Enter" && target?.nodeType === 1 && target.closest("a[href], area[href], summary")) return;
      const relayed = new KeyboardEvent("keydown", {
        key: e.key,
        code: e.code,
        repeat: e.repeat,
        altKey: e.altKey,
        ctrlKey: e.ctrlKey,
        metaKey: e.metaKey,
        shiftKey: e.shiftKey,
        bubbles: true,
        cancelable: true,
      });
      window.dispatchEvent(relayed);
      if (relayed.defaultPrevented) e.preventDefault();
    };
    doc.addEventListener("keydown", onKeyDown);

    cleanupRef.current = () => {
      ro?.disconnect();
      for (const img of images) img.removeEventListener("load", onImageLoad);
      doc.removeEventListener("click", onLinkClick);
      doc.removeEventListener("auxclick", onLinkClick);
      doc.removeEventListener("keydown", onKeyDown);
    };
  };

  return (
    <iframe
      ref={frameRef}
      className="html-body"
      title={t("reader.htmlTitle")}
      sandbox="allow-same-origin allow-popups"
      referrerPolicy="no-referrer"
      srcDoc={srcDoc}
      onLoad={onLoad}
      style={{ height: INITIAL_HEIGHT }}
      data-testid="message-html"
    />
  );
}
