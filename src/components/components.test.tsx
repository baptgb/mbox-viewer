import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import App from "../App";
import { resetMock } from "../api/mock";
import { setLang } from "../i18n";
import { resetStore, useStore } from "../store";
import { MessageList } from "./MessageList";
import { MessageView } from "./MessageView";
import { SearchBar } from "./SearchBar";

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

  it("un clic sur un libellé l'ajoute à la requête", async () => {
    render(<App />);
    const button = await screen.findByRole("button", { name: /Catégorie: Promotions/ });
    fireEvent.click(button);
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('label:"Catégorie: Promotions"'));
    await waitFor(() => expect(screen.getByTestId("result-count")).toHaveTextContent("2 résultats"));
  });
});
