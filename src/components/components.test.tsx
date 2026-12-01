import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { mockApi, resetMock } from "../api/mock";
import { setLang } from "../i18n";
import { resetStore, useStore } from "../store";
import { HtmlBody } from "./HtmlBody";
import { MessageList } from "./MessageList";
import { HTML_AUTO_RENDER_LIMIT, MessageView } from "./MessageView";
import type { Attachment, MessageDetail } from "../api";
import { SearchBar } from "./SearchBar";
import { Welcome } from "./Welcome";

async function initStore() {
  await act(async () => {
    await useStore.getState().init();
  });
}

beforeEach(() => {
  setLang("fr");
  resetMock();
  resetStore();
});

afterEach(() => {
  vi.restoreAllMocks();
});

/** Monte HtmlBody et charge `body` dans le document de l'iframe (jsdom ne charge pas srcdoc). */
function mountHtmlBody(body: string) {
  render(<HtmlBody html={body} inlineImages={[]} allowRemote={false} onBlocked={() => {}} />);
  const frame = screen.getByTestId("message-html") as HTMLIFrameElement;
  const doc = frame.contentDocument;
  if (!doc) throw new Error("document d'iframe attendu");
  doc.body.innerHTML = body;
  fireEvent.load(frame);
  return { frame, doc };
}

function click(el: Element, init: MouseEventInit = {}, type = "click"): MouseEvent {
  const ev = new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, ...init });
  el.dispatchEvent(ev);
  return ev;
}

describe("HtmlBody", () => {
  it("ouvre les liens http(s) via l'API, copie les mailto: et bloque tout autre schéma et toute navigation", async () => {
    const open = vi.spyOn(mockApi, "openExternal").mockResolvedValue();
    const copy = vi.spyOn(mockApi, "copyText").mockResolvedValue();
    const { frame, doc } = mountHtmlBody(
      `<a id="web" href="https://example.com/x"><span id="inner">lien</span></a>` +
        `<a id="js" href="javascript:alert(1)">js</a><a id="mail" href="mailto:a@b.c">mail</a>` +
        `<a id="anchor" href="#haut">ancre</a><a id="rel" href="page.html">relatif</a><p id="text">texte</p>`,
    );
    const sandbox = frame.getAttribute("sandbox") ?? "";
    expect(sandbox).not.toContain("allow-scripts");
    expect(sandbox).not.toContain("allow-popups-to-escape-sandbox");
    expect(sandbox).not.toContain("allow-top-navigation");

    const clicks = ["inner", "js", "mail", "anchor", "rel"].map((id) => click(doc.getElementById(id) as Element));
    expect(clicks.every((ev) => ev.defaultPrevented)).toBe(true);
    // clic hors lien : comportement par défaut conservé (sélection de texte…)
    expect(click(doc.getElementById("text") as Element).defaultPrevented).toBe(false);
    // clic du milieu
    expect(click(doc.getElementById("web") as Element, { button: 1 }, "auxclick").defaultPrevented).toBe(true);

    await waitFor(() => expect(open).toHaveBeenCalledTimes(2));
    expect(open.mock.calls.map((c) => c[0])).toEqual(["https://example.com/x", "https://example.com/x"]);
    // mailto: → adresse copiée (archive en lecture seule) ; javascript: → toast
    await waitFor(() => expect(copy).toHaveBeenCalledWith("a@b.c"));
    expect(useStore.getState().toasts.some((x) => x.message === "Ce type de lien ne peut pas être ouvert depuis l'application.")).toBe(true);
  });

  it("relaie les raccourcis clavier pressés dans l'iframe vers la fenêtre", () => {
    const { doc } = mountHtmlBody(`<p id="p">x</p><a id="l" href="https://example.com">l</a>`);
    const seen: string[] = [];
    const onKey = (e: KeyboardEvent) => {
      seen.push(e.key);
      if (e.key === "j") e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    try {
      const j = new KeyboardEvent("keydown", { key: "j", bubbles: true, cancelable: true });
      doc.getElementById("p")?.dispatchEvent(j);
      expect(j.defaultPrevented).toBe(true);
      doc.getElementById("p")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      // Entrée sur un lien focalisé : activation du lien, pas d'« ouvrir le message »
      doc.getElementById("l")?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      expect(seen).toEqual(["j", "Escape"]);
    } finally {
      window.removeEventListener("keydown", onKey);
    }
  });
});

describe("MessageList", () => {
  it("affiche le compteur et les lignes de la mailbox mock", async () => {
    await initStore();
    render(<MessageList />);
    expect(screen.getByTestId("result-count")).toHaveTextContent(/45 messages/);
    const rows = screen.getAllByTestId("message-row");
    expect(rows.length).toBeGreaterThan(5);
    expect(rows[0]).toHaveTextContent("[atlas/api] Pull request #42 : recherche plein texte");
  });

  it("surligne les termes de la recherche et l'extrait", async () => {
    await initStore();
    render(<MessageList />);
    await act(async () => {
      await useStore.getState().runSearch("tantivy");
    });
    expect(screen.getByTestId("result-count")).toHaveTextContent(/résultats?/);
    const marks = screen.getAllByTestId("message-row").flatMap((row) => Array.from(row.querySelectorAll("mark")));
    expect(marks.length).toBeGreaterThan(0);
    expect(marks.every((m) => /tantivy/i.test(m.textContent ?? ""))).toBe(true);
    // l'extrait backend (<b>) n'est jamais injecté comme HTML
    expect(document.querySelector(".row b")).toBeNull();
  });

  it("état vide explicite", async () => {
    await initStore();
    render(<MessageList />);
    await act(async () => {
      await useStore.getState().runSearch("zzzzintrouvable");
    });
    expect(screen.getByTestId("empty-results")).toHaveTextContent("Aucun message ne correspond à votre recherche.");
  });

  it("un clic sélectionne la ligne et ouvre le message", async () => {
    await initStore();
    render(
      <>
        <MessageList />
        <MessageView />
      </>,
    );
    const row = screen.getAllByTestId("message-row")[1];
    if (!row) throw new Error("ligne attendue");
    fireEvent.click(row);
    await waitFor(() => expect(screen.getByTestId("message-view")).toBeInTheDocument());
    expect(row).toHaveAttribute("aria-selected", "true");
    await waitFor(() => expect(within(screen.getByTestId("message-view")).getByRole("heading", { level: 1 })).toHaveTextContent("Match de foot"));
  });
});

/** Fait défiler l'élément comme l'utilisateur (scrollTop + événement scroll). */
function userScroll(el: HTMLElement, top: number) {
  el.scrollTop = top;
  fireEvent.scroll(el);
}

/** jsdom n'implémente pas scrollTo : on applique la position demandée pour suivre l'état réel. */
function trackScrollTo(target: Element | typeof Element.prototype) {
  return vi.spyOn(target, "scrollTo").mockImplementation(function (this: Element, arg?: ScrollToOptions | number) {
    const top = typeof arg === "object" ? arg.top : arg;
    if (typeof top === "number") this.scrollTop = top;
  } as Element["scrollTo"]);
}

function scrollCalls(spy: { mock: { calls: unknown[][] } }): number[] {
  return spy.mock.calls.map((c) => {
    const arg = c[0] as ScrollToOptions | number | undefined;
    return typeof arg === "object" ? (arg.top ?? -1) : (arg ?? -1);
  });
}

describe("MessageList — défilement", () => {
  it("le chargement d'une page ne ramène pas la liste sur le message sélectionné", async () => {
    useStore.setState({ pageSize: 10 });
    await initStore();
    render(<MessageList />);
    const row = screen.getAllByTestId("message-row")[2];
    if (!row) throw new Error("ligne attendue");
    fireEvent.click(row);
    const list = screen.getByTestId("message-list");
    userScroll(list, 500);
    const spy = trackScrollTo(list);
    await act(async () => {
      await useStore.getState().loadMore();
    });
    expect(useStore.getState().results.length).toBeGreaterThan(10);
    expect(scrollCalls(spy).filter((top) => top < 500)).toEqual([]);
    expect(list.scrollTop).toBe(500);
  });

  it("la navigation clavier fait défiler jusqu'à la sélection hors écran", async () => {
    await initStore();
    render(<MessageList />);
    const list = screen.getByTestId("message-list");
    // jsdom ne calcule pas scrollHeight (le virtualiseur borne le défilement avec)
    Object.defineProperty(list, "scrollHeight", { configurable: true, get: () => useStore.getState().results.length * 62 });
    const spy = trackScrollTo(list);
    await act(async () => {
      useStore.getState().select(useStore.getState().results[30]?.id ?? -1);
    });
    await waitFor(() => expect(spy).toHaveBeenCalled());
    expect(list.scrollTop).toBeGreaterThanOrEqual(31 * 62 - 800);
    expect(list.scrollTop).toBeLessThanOrEqual(30 * 62);
  });

  it("changer le tri ou relancer la même recherche remonte en haut", async () => {
    await initStore();
    render(<MessageList />);
    const list = screen.getByTestId("message-list");
    userScroll(list, 900);
    const spy = trackScrollTo(list);
    await act(async () => {
      useStore.getState().setSort("date_asc");
    });
    await waitFor(() => expect(useStore.getState().searchStatus).toBe("ready"));
    expect(scrollCalls(spy)).toContain(0);
    spy.mockClear();
    userScroll(list, 900);
    await act(async () => {
      await useStore.getState().runSearch(useStore.getState().query);
    });
    expect(scrollCalls(spy)).toContain(0);
  });
});

describe("SearchBar", () => {
  it("lance la recherche à Entrée et mémorise l'historique", async () => {
    await initStore();
    render(
      <>
        <SearchBar />
        <MessageList />
      </>,
    );
    const input = screen.getByTestId("search-input");
    fireEvent.change(input, { target: { value: "from:julien" } });
    fireEvent.submit(input.closest("form") as HTMLFormElement);
    await waitFor(() => expect(useStore.getState().activeQuery).toBe("from:julien"));
    await waitFor(() => expect(screen.getByTestId("result-count")).toHaveTextContent(/^3 résultats$/));
    expect(useStore.getState().history[0]).toBe("from:julien");

    fireEvent.click(screen.getByRole("button", { name: "Effacer la recherche" }));
    await waitFor(() => expect(screen.getByTestId("result-count")).toHaveTextContent("45 messages"));
  });

  it("recherche automatiquement après le debounce", async () => {
    await initStore();
    render(<SearchBar />);
    fireEvent.change(screen.getByTestId("search-input"), { target: { value: "annecy" } });
    expect(useStore.getState().activeQuery).toBe("");
    await waitFor(() => expect(useStore.getState().activeQuery).toBe("annecy"), { timeout: 2000 });
    await waitFor(() => expect(useStore.getState().total).toBe(4));
  });

  it("la recherche avancée génère la requête texte", async () => {
    await initStore();
    render(<SearchBar />);
    fireEvent.click(screen.getByRole("button", { name: "Recherche avancée" }));
    const dialog = screen.getByTestId("advanced-search");
    fireEvent.change(within(dialog).getByLabelText("De"), { target: { value: "Léa Dubois" } });
    fireEvent.click(within(dialog).getByLabelText("Contenant une pièce jointe"));
    expect(screen.getByTestId("advanced-query")).toHaveTextContent('from:"Léa Dubois" has:attachment');
    fireEvent.submit(dialog);
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('from:"Léa Dubois" has:attachment'));
    expect(screen.getByTestId("search-input")).toHaveValue('from:"Léa Dubois" has:attachment');
    expect(screen.queryByTestId("advanced-search")).toBeNull();
  });

  it("affiche les avertissements du parseur en puces", async () => {
    await initStore();
    const { SearchWarnings } = await import("./SearchBar");
    render(<SearchWarnings />);
    await act(async () => {
      await useStore.getState().runSearch("foo:bar");
    });
    expect(screen.getByTestId("search-warnings")).toHaveTextContent("foo:");
  });
});

describe("MessageView", () => {
  it("rend le HTML assaini dans une iframe sandbox et bloque les images distantes", async () => {
    await initStore();
    render(<MessageView />);
    await act(async () => {
      await useStore.getState().runSearch("subject:collection");
    });
    const id = useStore.getState().results[0]?.id ?? -1;
    await act(async () => {
      await useStore.getState().openMessage(id);
    });
    const frame = screen.getByTestId("message-html");
    expect(frame).toHaveAttribute("sandbox");
    expect(frame.getAttribute("sandbox")).not.toContain("allow-scripts");
    const doc = frame.getAttribute("srcdoc") ?? "";
    expect(doc).not.toMatch(/<script/i);
    expect(doc).not.toContain("onclick");
    expect(doc).toContain("data:image/png;base64,");
    expect(doc).not.toContain("images.lumen-boutique.example");
    const banner = await screen.findByTestId("remote-images-banner");
    expect(banner).toHaveTextContent("2 images distantes");
    fireEvent.click(screen.getByTestId("show-images"));
    await waitFor(() => expect(screen.getByTestId("message-html").getAttribute("srcdoc")).toContain("images.lumen-boutique.example"));
    expect(screen.queryByTestId("remote-images-banner")).toBeNull();
  });

  it("texte brut : liens cliquables, pièces jointes et fil", async () => {
    await initStore();
    render(<MessageView />);
    await act(async () => {
      await useStore.getState().runSearch("subject:migration");
    });
    await act(async () => {
      await useStore.getState().openMessage(useStore.getState().results[0]?.id ?? -1);
    });
    const link = screen.getByRole("link", { name: "https://doc.rust-lang.org/book/" });
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");

    await act(async () => {
      await useStore.getState().runSearch("annecy has:attachment");
    });
    await act(async () => {
      await useStore.getState().openMessage(useStore.getState().results[0]?.id ?? -1);
    });
    expect(screen.getAllByTestId("attachment")).toHaveLength(2);
    expect(screen.getByText("Conversation (4 messages)")).toBeInTheDocument();
  });

  it("affiche la source brute", async () => {
    await initStore();
    render(<MessageView />);
    await act(async () => {
      await useStore.getState().openMessage(0);
    });
    fireEvent.click(screen.getByTestId("toggle-source"));
    expect(await screen.findByTestId("message-source")).toHaveTextContent("Message-ID:");
  });
});

const ENTITY = /&(amp|lt|gt|quot|#\d+);/;

/** Remplace le détail renvoyé par l'API mock pour le message ouvert. */
function patchDetail(patch: (d: MessageDetail) => MessageDetail) {
  const original = mockApi.getMessage.bind(mockApi);
  vi.spyOn(mockApi, "getMessage").mockImplementation(async (mailboxId, id) => patch(await original(mailboxId, id)));
}

async function openFirst(query: string) {
  await act(async () => {
    await useStore.getState().runSearch(query);
  });
  await act(async () => {
    await useStore.getState().openMessage(useStore.getState().results[0]?.id ?? -1);
  });
}

const attachment = (over: Partial<Attachment>): Attachment => ({
  index: 0,
  filename: null,
  mime_type: "application/octet-stream",
  size: 1000,
  content_id: null,
  is_inline: false,
  ...over,
});

describe("aperçus (preview échappé HTML par le backend)", () => {
  it("liste, requête vide : « > » et « & » affichés décodés", async () => {
    await initStore();
    // requête vide (snippet null) : on ne garde que les messages concernés (liste virtualisée)
    const wanted = useStore.getState().results.filter((m) => /budget|^Re: Réunion de lancement/.test(m.subject));
    expect(useStore.getState().activeQuery).toBe("");
    expect(wanted.every((m) => m.snippet === null)).toBe(true);
    act(() => useStore.setState({ results: wanted }));
    render(<MessageList />);
    const snippets = screen.getAllByTestId("message-row").map((r) => r.querySelector(".row-snippet")?.textContent ?? "");
    expect(snippets.some((t) => t.includes("> Je te propose"))).toBe(true);
    expect(snippets.some((t) => t.includes("(R&D comprise)"))).toBe(true);
    expect(snippets.some((t) => ENTITY.test(t))).toBe(false);
  });

  it("liste, filtre sans terme texte puis terme texte surligné sur le texte décodé", async () => {
    await initStore();
    render(<MessageList />);
    await act(async () => {
      await useStore.getState().runSearch("subject:budget");
    });
    const row = () => screen.getAllByTestId("message-row")[0]?.querySelector(".row-snippet");
    expect(row()?.textContent).toContain("(R&D comprise)");
    expect(row()?.textContent).not.toMatch(ENTITY);
    await act(async () => {
      useStore.setState({ results: useStore.getState().results.map((m) => ({ ...m, snippet: null })), highlightTerms: ["comprise"] });
    });
    expect(row()?.querySelector("mark")?.textContent).toBe("comprise");
    expect(row()?.textContent).toContain("(R&D comprise)");
  });

  it("fil de discussion : aperçus décodés", async () => {
    await initStore();
    render(<MessageView />);
    await openFirst("subject:lancement");
    const previews = Array.from(document.querySelectorAll(".thread-preview"), (e) => e.textContent ?? "");
    expect(previews.length).toBeGreaterThan(1);
    expect(previews.some((t) => t.includes("> Je te propose"))).toBe(true);
    expect(previews.some((t) => ENTITY.test(t))).toBe(false);
  });
});

describe("pièces jointes", () => {
  it("liste un PDF inline avec Content-ID et masque seulement l'image affichée via cid:", async () => {
    patchDetail((d) => ({
      ...d,
      html_body: '<p>Bonjour</p><img src="cid:logo@example.com">',
      attachments: [
        attachment({ index: 0, filename: "logo.png", mime_type: "image/png", content_id: "logo@example.com", is_inline: true }),
        attachment({ index: 1, filename: "facture.pdf", mime_type: "application/pdf", content_id: "facture@example.com", is_inline: true }),
        attachment({ index: 2, filename: "photo.jpg", mime_type: "image/jpeg", content_id: "photo@example.com", is_inline: true }),
      ],
      inline_images: [{ content_id: "logo@example.com", mime_type: "image/png", data_url: "data:image/png;base64,AA==" }],
    }));
    await initStore();
    render(<MessageView />);
    await openFirst("subject:migration");
    const names = screen.getAllByTestId("attachment").map((li) => li.querySelector(".att-name")?.textContent);
    expect(names).toEqual(["facture.pdf", "photo.jpg"]);
  });

  it("« Enregistrer » délègue le dialogue au backend et affiche le chemin écrit", async () => {
    const save = vi.spyOn(mockApi, "saveAttachment").mockResolvedValue("/Users/camille/Downloads/x.command");
    await initStore();
    render(<MessageView />);
    await openFirst("annecy has:attachment");
    fireEvent.click(screen.getAllByRole("button", { name: /^Enregistrer… / })[0] as HTMLElement);
    await waitFor(() => expect(save).toHaveBeenCalledWith(useStore.getState().activeMailboxId, useStore.getState().openId, 0));
    await waitFor(() => expect(useStore.getState().toasts.slice(-1)[0]).toMatchObject({ kind: "success", message: "/Users/camille/Downloads/x.command" }));
  });

  it("« Enregistrer » annulé (null) : aucun toast", async () => {
    vi.spyOn(mockApi, "saveAttachment").mockResolvedValue(null);
    await initStore();
    render(<MessageView />);
    await openFirst("annecy has:attachment");
    fireEvent.click(screen.getAllByRole("button", { name: /^Enregistrer… / })[0] as HTMLElement);
    await act(async () => {});
    expect(useStore.getState().toasts).toEqual([]);
  });

  it("une pièce jointe avec Content-ID mais is_inline=false est listée (facture style Apple Mail)", async () => {
    await initStore();
    render(<MessageView />);
    await openFirst("subject:facture");
    const att = useStore.getState().detail?.attachments[0];
    expect(att?.content_id).not.toBeNull();
    expect(att?.is_inline).toBe(false);
    expect(screen.getAllByTestId("attachment").map((li) => li.textContent)).toEqual([expect.stringContaining("Facture_2024-118.pdf")]);
  });

  it("affiche le nom de pièce jointe assaini (contrôles et bidi remplacés)", async () => {
    patchDetail((d) => ({ ...d, attachments: [attachment({ index: 0, filename: "facture\u202Efdp.exe" })] }));
    await initStore();
    render(<MessageView />);
    await openFirst("subject:migration");
    expect(screen.getByTestId("attachment").querySelector(".att-name")?.textContent).toBe("facture_fdp.exe");
  });
});

describe("HTML volumineux", () => {
  it("affiche le texte au-delà du seuil et le HTML seulement à la demande", async () => {
    patchDetail((d) => ({
      ...d,
      html_body: `<p>${"x".repeat(HTML_AUTO_RENDER_LIMIT)}</p>`,
      text_body: "Version texte du message",
    }));
    await initStore();
    render(<MessageView />);
    await openFirst("subject:migration");
    expect(screen.getByTestId("large-html-banner")).toBeInTheDocument();
    expect(screen.queryByTestId("message-html")).toBeNull();
    expect(screen.getByTestId("message-text")).toHaveTextContent("Version texte du message");
    fireEvent.click(screen.getByTestId("show-large-html"));
    expect(await screen.findByTestId("message-html")).toBeInTheDocument();
    expect(screen.queryByTestId("large-html-banner")).toBeNull();
  });

  it("message tronqué (truncated: true) : bandeau discret, fr puis en ; absent sinon", async () => {
    await initStore();
    const { unmount } = render(<MessageView />);
    await openFirst("subject:migration");
    expect(screen.queryByTestId("truncated-banner")).toBeNull();
    await openFirst('subject:"Photos de Noël" -subject:Re');
    const banner = screen.getByTestId("truncated-banner");
    expect(banner).toHaveAttribute("role", "status");
    expect(banner).toHaveTextContent("Message très volumineux : seuls les 64 premiers Mio ont été analysés, le corps peut être incomplet.");
    unmount();
    setLang("en");
    render(<MessageView />);
    expect(screen.getByTestId("truncated-banner")).toHaveTextContent(
      "Very large message: only the first 64 MiB were parsed, the body may be incomplete.",
    );
  });
});

describe("Welcome", () => {
  it("met la zone de dépôt en surbrillance pendant le survol natif de fichiers", async () => {
    let hover: ((active: boolean) => void) | null = null;
    const off = vi.fn();
    vi.spyOn(mockApi, "onDragHover").mockImplementation(async (cb) => {
      hover = cb;
      return off;
    });
    const { unmount } = render(<Welcome />);
    await waitFor(() => expect(hover).not.toBeNull());
    const zone = screen.getByTestId("welcome-drop");
    expect(zone).not.toHaveClass("is-dragging");
    act(() => hover?.(true));
    expect(zone).toHaveClass("is-dragging");
    act(() => hover?.(false));
    expect(zone).not.toHaveClass("is-dragging");
    unmount();
    expect(off).toHaveBeenCalled();
  });

  it("mode mock : dragenter/dragleave de fichiers sur la fenêtre", async () => {
    const subscribe = vi.spyOn(mockApi, "onDragHover");
    render(<Welcome />);
    await waitFor(() => expect(subscribe).toHaveBeenCalled());
    await subscribe.mock.results[0]?.value;
    const zone = screen.getByTestId("welcome-drop");
    const drag = (type: string) => {
      const ev = new Event(type, { bubbles: true });
      Object.defineProperty(ev, "dataTransfer", { value: { types: ["Files"] } });
      window.dispatchEvent(ev);
    };
    act(() => drag("dragenter"));
    await waitFor(() => expect(zone).toHaveClass("is-dragging"));
    act(() => drag("dragleave"));
    await waitFor(() => expect(zone).not.toHaveClass("is-dragging"));
  });
});

describe("App", () => {
  it("affiche l'accueil quand aucune mailbox n'est ouverte", async () => {
    resetMock({ empty: true });
    render(<App />);
    expect(await screen.findByTestId("welcome")).toBeInTheDocument();
    expect(screen.getByTestId("open-button")).toBeInTheDocument();
  });

  it("affiche la mailbox mock, navigue au clavier et ferme avec Échap", async () => {
    render(<App />);
    expect(await screen.findByTestId("sidebar-mailbox")).toHaveTextContent("Tous les messages");
    await waitFor(() => expect(screen.getAllByTestId("message-row").length).toBeGreaterThan(0));
    fireEvent.keyDown(window, { key: "j" });
    await waitFor(() => expect(screen.getByTestId("message-view")).toBeInTheDocument());
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("message-view")).toBeNull());
    fireEvent.keyDown(window, { key: "/" });
    expect(screen.getByTestId("search-input")).toHaveFocus();
  });

  it("volet de lecture masqué : refermer un message restaure la position de la liste", async () => {
    render(<App />);
    await waitFor(() => expect(screen.getAllByTestId("message-row").length).toBeGreaterThan(0));
    fireEvent.click(screen.getByTestId("toggle-reader"));
    userScroll(screen.getByTestId("message-list"), 1200);
    const row = screen.getAllByTestId("message-row").find((r) => r.getAttribute("data-id") === String(useStore.getState().results[22]?.id));
    if (!row) throw new Error("ligne attendue");
    fireEvent.click(row);
    fireEvent.keyDown(window, { key: "Enter" });
    await waitFor(() => expect(screen.getByTestId("message-view")).toBeInTheDocument());
    expect(screen.queryByTestId("message-list")).toBeNull();
    trackScrollTo(Element.prototype);
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.getByTestId("message-list")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByTestId("message-list").scrollTop).toBe(1200));
    // la ligne sélectionnée est visible (rendue par la liste virtualisée)
    expect(screen.getByTestId("message-list").querySelector('[aria-selected="true"]')).not.toBeNull();
  });

  it("une mailbox obsolète (stale) affiche l'état et le bouton Réindexer, pas une liste vide", async () => {
    // fichier modifié depuis la dernière session : restauré « stale » par list_mailboxes
    const original = mockApi.listMailboxes.bind(mockApi);
    vi.spyOn(mockApi, "listMailboxes").mockImplementation(async () =>
      (await original()).map((m) => ({ ...m, status: "stale" as const, status_message: "Fichier modifié" })),
    );
    const search = vi.spyOn(mockApi, "search");
    render(<App />);
    const panel = await screen.findByTestId("mailbox-state");
    expect(panel).toHaveTextContent("Le fichier a été modifié");
    expect(within(panel).getByRole("button", { name: "Réindexer" })).toBeInTheDocument();
    expect(screen.queryByTestId("message-list")).toBeNull();
    expect(screen.queryByText("Recherche…")).toBeNull();
    expect(search).not.toHaveBeenCalled();
  });

  it("un clic sur un libellé l'ajoute à la requête", async () => {
    render(<App />);
    const button = await screen.findByRole("button", { name: /Catégorie: Promotions/ });
    fireEvent.click(button);
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('label:"Catégorie: Promotions"'));
    await waitFor(() => expect(screen.getByTestId("result-count")).toHaveTextContent("2 résultats"));
  });
});
