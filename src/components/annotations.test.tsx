import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { mockApi, resetMock } from "../api/mock";
import type { IndexingProgress, MailboxInfo } from "../api";
import { setLang } from "../i18n";
import { connectBackendEvents, resetStore, useStore } from "../store";
import { ContextMenu } from "./ContextMenu";
import { MailboxState } from "./MailboxState";
import { Sidebar } from "./Sidebar";
import { MessageList } from "./MessageList";
import { MessageView } from "./MessageView";
import { TagPicker } from "./TagPicker";

beforeEach(() => {
  setLang("fr");
  resetMock();
  resetStore();
});

afterEach(() => {
  vi.restoreAllMocks();
});

async function initStore() {
  await act(async () => {
    await useStore.getState().init();
  });
}

async function renderApp() {
  render(<App />);
  await waitFor(() => expect(screen.getAllByTestId("message-row").length).toBeGreaterThan(5));
  await screen.findAllByTestId("sidebar-tag");
}

function rowEl(index: number): HTMLElement {
  const row = screen.getAllByTestId("message-row")[index];
  if (!row) throw new Error(`ligne ${index} attendue`);
  return row;
}

function rowId(index: number): number {
  return Number(rowEl(index).getAttribute("data-id"));
}

function sidebarItem(kind: "folder" | "tag", name: string): HTMLElement {
  const el = screen.getAllByTestId(`sidebar-${kind}`).find((x) => x.getAttribute("data-name") === name);
  if (!el) throw new Error(`${kind} « ${name} » attendu`);
  return el;
}

const ann = () => {
  const a = useStore.getState().annotations;
  if (!a) throw new Error("annotations attendues");
  return a;
};
const tagId = (name: string) => ann().tags.find((x) => x.name === name)?.id ?? "";
const folderId = (name: string) => ann().folders.find((x) => x.name === name)?.id ?? "";

describe("ContextMenu", () => {
  it("clavier : flèches (éléments désactivés sautés), sous-menu → / ←, Échap", () => {
    const onClose = vi.fn();
    render(
      <ContextMenu
        x={10}
        y={10}
        label="Menu"
        onClose={onClose}
        entries={[
          { type: "item", key: "a", label: "Alpha", onSelect: vi.fn() },
          { type: "item", key: "d", label: "Désactivé", disabled: true, onSelect: vi.fn() },
          { type: "submenu", key: "s", label: "Sous-menu", entries: [{ type: "item", key: "x", label: "Xi", onSelect: vi.fn() }] },
        ]}
      />,
    );
    const menu = screen.getByRole("menu", { name: "Menu" });
    expect(menu).toHaveFocus();
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(screen.getByRole("menuitem", { name: "Alpha" })).toHaveFocus();
    fireEvent.keyDown(document.activeElement as Element, { key: "ArrowDown" });
    expect(screen.getByRole("menuitem", { name: "Sous-menu" })).toHaveFocus();
    fireEvent.keyDown(document.activeElement as Element, { key: "ArrowRight" });
    expect(screen.getByRole("menuitem", { name: "Xi" })).toHaveFocus();
    fireEvent.keyDown(document.activeElement as Element, { key: "ArrowLeft" });
    expect(screen.queryByRole("menuitem", { name: "Xi" })).toBeNull();
    expect(screen.getByRole("menuitem", { name: "Sous-menu" })).toHaveFocus();
    fireEvent.keyDown(document.activeElement as Element, { key: "End" });
    fireEvent.keyDown(document.activeElement as Element, { key: "ArrowDown" });
    expect(screen.getByRole("menuitem", { name: "Alpha" })).toHaveFocus();
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("activation au clic, case à cocher qui garde le menu ouvert, clic extérieur", () => {
    const onClose = vi.fn();
    const onA = vi.fn();
    const onCheck = vi.fn();
    render(
      <ContextMenu
        x={10}
        y={10}
        label="Menu"
        onClose={onClose}
        entries={[
          { type: "item", key: "c", label: "Rouge", checked: "mixed", keepOpen: true, swatch: "#f00", onSelect: onCheck },
          { type: "item", key: "a", label: "Alpha", onSelect: onA },
        ]}
      />,
    );
    const check = screen.getByRole("menuitemcheckbox", { name: "Rouge" });
    expect(check).toHaveAttribute("aria-checked", "mixed");
    fireEvent.click(check);
    expect(onCheck).toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("menuitem", { name: "Alpha" }));
    expect(onA).toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.mouseDown(document.body);
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("capte le clavier (aucun raccourci global derrière) et reste dans la fenêtre", () => {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return this.classList.contains("ctx-menu") ? new DOMRect(0, 0, 200, 300) : new DOMRect(0, 0, 0, 0);
    });
    const onWindowKey = vi.fn();
    window.addEventListener("keydown", onWindowKey);
    try {
      render(<ContextMenu x={950} y={700} label="Menu" onClose={() => {}} entries={[{ type: "item", key: "a", label: "Alpha", onSelect: () => {} }]} />);
      const menu = screen.getByRole("menu");
      fireEvent.keyDown(menu, { key: "j" });
      expect(onWindowKey).not.toHaveBeenCalled();
      // fenêtre jsdom : 1024 × 768, marge 4 px
      expect(menu.style.left).toBe("820px");
      expect(menu.style.top).toBe("464px");
    } finally {
      window.removeEventListener("keydown", onWindowKey);
    }
  });
});

describe("Sélection multiple", () => {
  it("Cmd/Ctrl+clic ajoute, Maj+clic sélectionne une plage, compteur « N sélectionnés »", async () => {
    await initStore();
    render(<MessageList />);
    fireEvent.click(rowEl(0));
    fireEvent.click(rowEl(2), { metaKey: true });
    expect(useStore.getState().selectedIds).toEqual([rowId(0), rowId(2)]);
    expect(rowEl(2)).toHaveAttribute("aria-selected", "true");
    expect(rowEl(1)).toHaveAttribute("aria-selected", "false");
    expect(screen.getByTestId("selection-count")).toHaveTextContent("2 sélectionnés");
    fireEvent.click(rowEl(4), { shiftKey: true });
    expect(useStore.getState().selectedIds).toEqual([rowId(2), rowId(3), rowId(4)]);
    expect(screen.getByTestId("selection-count")).toHaveTextContent("3 sélectionnés");
    // Ctrl+clic sur une ligne sélectionnée : la retire
    fireEvent.click(rowEl(3), { ctrlKey: true });
    expect(useStore.getState().selectedIds).toEqual([rowId(2), rowId(4)]);
  });

  it("Cmd/Ctrl+A sélectionne tout ; Échap désélectionne avant de fermer le message", async () => {
    await renderApp();
    fireEvent.click(rowEl(1));
    await waitFor(() => expect(screen.getByTestId("message-view")).toBeInTheDocument());
    fireEvent.keyDown(window, { key: "a", metaKey: true });
    expect(useStore.getState().selectedIds).toHaveLength(useStore.getState().results.length);
    expect(screen.getByTestId("selection-count")).toHaveTextContent(`${useStore.getState().results.length} sélectionnés`);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(useStore.getState().selectedIds).toEqual([rowId(1)]);
    expect(screen.queryByTestId("selection-count")).toBeNull();
    expect(screen.getByTestId("message-view")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("message-view")).toBeNull());
  });

  it("Cmd/Ctrl+A dans le champ de recherche garde le comportement natif", async () => {
    await renderApp();
    const input = screen.getByTestId("search-input");
    input.focus();
    fireEvent.keyDown(input, { key: "a", ctrlKey: true });
    expect(useStore.getState().selectedIds).toEqual([]);
  });
});

describe("Menu contextuel des lignes", () => {
  it("Tags : cases colorées, application et retrait sur la ligne", async () => {
    await renderApp();
    const spy = vi.spyOn(mockApi, "setMessageTags");
    const id = rowId(0);
    fireEvent.contextMenu(rowEl(0), { clientX: 100, clientY: 100 });
    const menu = screen.getByRole("menu", { name: "Actions pour 1 message" });
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Tags" }));
    const opt = screen.getByRole("menuitemcheckbox", { name: "À traiter" });
    expect(opt).toHaveAttribute("aria-checked", "false");
    fireEvent.click(opt);
    await waitFor(() => expect(spy).toHaveBeenCalledWith(useStore.getState().activeMailboxId, [id], [tagId("À traiter")], []));
    await waitFor(() => expect(screen.getByRole("menuitemcheckbox", { name: "À traiter" })).toHaveAttribute("aria-checked", "true"));
    expect(within(rowEl(0)).getByTestId("row-tags")).toHaveAttribute("title", expect.stringContaining("À traiter"));
    fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "À traiter" }));
    await waitFor(() => expect(spy).toHaveBeenLastCalledWith(useStore.getState().activeMailboxId, [id], [], [tagId("À traiter")]));
  });

  it("agit sur toute la sélection quand la ligne en fait partie (état mixte)", async () => {
    await renderApp();
    fireEvent.click(rowEl(0));
    fireEvent.click(rowEl(1), { metaKey: true });
    await act(async () => {
      await useStore.getState().setTags([rowId(0)], [tagId("Client Atlas")], []);
    });
    fireEvent.contextMenu(rowEl(1), { clientX: 100, clientY: 100 });
    const menu = screen.getByRole("menu", { name: "Actions pour 2 messages" });
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Tags" }));
    expect(screen.getByRole("menuitemcheckbox", { name: "Client Atlas" })).toHaveAttribute("aria-checked", "mixed");
  });

  it("Ajouter au dossier, Retirer du dossier (requête folder:) et copie de l'expéditeur", async () => {
    await renderApp();
    const copy = vi.spyOn(mockApi, "copyText").mockResolvedValue();
    const add = vi.spyOn(mockApi, "addToFolder");
    const id = rowId(0);
    fireEvent.contextMenu(rowEl(0), { clientX: 100, clientY: 100 });
    expect(screen.queryByRole("menuitem", { name: /Retirer du dossier/ })).toBeNull();
    fireEvent.click(screen.getByRole("menuitem", { name: "Ajouter au dossier" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Voyages" }));
    await waitFor(() => expect(add).toHaveBeenCalledWith(useStore.getState().activeMailboxId, folderId("Voyages"), [id]));
    await waitFor(() => expect(ann().folders.find((f) => f.name === "Voyages")?.count).toBe(5));

    const sender = useStore.getState().results.find((m) => m.id === id)?.from[0]?.address;
    fireEvent.contextMenu(rowEl(0), { clientX: 100, clientY: 100 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Copier l'adresse de l'expéditeur" }));
    await waitFor(() => expect(copy).toHaveBeenCalledWith(sender));

    await act(async () => {
      await useStore.getState().runSearch('folder:"Voyages"');
    });
    expect(useStore.getState().total).toBe(5);
    fireEvent.contextMenu(rowEl(0), { clientX: 100, clientY: 100 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Retirer du dossier « Voyages »" }));
    await waitFor(() => expect(useStore.getState().total).toBe(4));
    expect(screen.getAllByTestId("message-row")).toHaveLength(4);
  });

  it("« Nouveau tag… » crée le tag et l'applique à la ligne", async () => {
    await renderApp();
    const id = rowId(2);
    fireEvent.contextMenu(rowEl(2), { clientX: 100, clientY: 100 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Tags" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Nouveau tag…" }));
    const dialog = await screen.findByTestId("name-dialog");
    expect(dialog).toHaveTextContent("Il sera appliqué au message sélectionné.");
    fireEvent.change(within(dialog).getByTestId("name-input"), { target: { value: "Important pour moi" } });
    fireEvent.click(within(dialog).getByTestId("color-violet"));
    fireEvent.click(within(dialog).getByTestId("name-submit"));
    await waitFor(() => expect(screen.queryByTestId("name-dialog")).toBeNull());
    const tag = ann().tags.find((x) => x.name === "Important pour moi");
    expect(tag).toMatchObject({ color: 12, count: 1 });
    expect(useStore.getState().results.find((m) => m.id === id)?.tag_ids).toContain(tag?.id);
  });
});

describe("Sélecteur de tags", () => {
  it("affiche l'état des tags pour la sélection, coche/décoche et crée un tag", async () => {
    await initStore();
    await act(async () => {
      await useStore.getState().loadAnnotations();
    });
    const [a, b] = useStore.getState().results;
    if (!a || !b) throw new Error("messages attendus");
    const atlas = tagId("Client Atlas");
    await act(async () => {
      await useStore.getState().setTags([a.id], [atlas], []);
    });
    act(() => useStore.getState().openTagPicker({ ids: [a.id, b.id], x: 20, y: 20 }));
    render(<TagPicker />);
    const picker = screen.getByTestId("tag-picker");
    const option = () => within(picker).getAllByTestId("tag-picker-option").find((o) => o.textContent?.includes("Client Atlas"));
    expect(option()).toHaveAttribute("data-state", "mixed");
    fireEvent.click(option() as HTMLElement);
    await waitFor(() => expect(option()).toHaveAttribute("data-state", "true"));
    fireEvent.click(option() as HTMLElement);
    await waitFor(() => expect(option()).toHaveAttribute("data-state", "false"));

    const input = within(picker).getByTestId("tag-picker-input");
    expect(input).toHaveFocus();
    fireEvent.change(input, { target: { value: "Relu" } });
    expect(within(picker).getByTestId("tag-picker-create")).toHaveTextContent("Créer le tag « Relu »");
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(ann().tags.some((x) => x.name === "Relu")).toBe(true));
    expect(ann().tags.find((x) => x.name === "Relu")?.count).toBe(2);
    fireEvent.keyDown(input, { key: "Escape" });
    expect(useStore.getState().tagPicker).toBeNull();
  });

  it("raccourci t : ouvre le sélecteur sur la sélection", async () => {
    await renderApp();
    fireEvent.click(rowEl(0));
    fireEvent.keyDown(window, { key: "t" });
    expect(await screen.findByTestId("tag-picker")).toBeInTheDocument();
    expect(useStore.getState().tagPicker?.ids).toEqual([rowId(0)]);
  });
});

describe("Glisser-déposer (pointer events)", () => {
  it("glisser une ligne sur un dossier : fantôme, cible surlignée, ajout, clic suivant ignoré", async () => {
    await renderApp();
    const add = vi.spyOn(mockApi, "addToFolder");
    const id = rowId(3);
    const folder = sidebarItem("folder", "Voyages");
    fireEvent.pointerDown(rowEl(3), { pointerId: 1, button: 0, clientX: 300, clientY: 200 });
    expect(screen.queryByTestId("drag-ghost")).toBeNull();
    fireEvent.pointerMove(folder, { pointerId: 1, clientX: 80, clientY: 400 });
    expect(screen.getByTestId("drag-ghost")).toHaveTextContent("1 message");
    expect(folder.closest("li")).toHaveClass("is-drop-target");
    expect(sidebarItem("tag", "Client Atlas").closest("li")).toHaveClass("is-drop-candidate");
    fireEvent.pointerUp(folder, { pointerId: 1, clientX: 80, clientY: 400 });
    expect(screen.queryByTestId("drag-ghost")).toBeNull();
    await waitFor(() => expect(add).toHaveBeenCalledWith(useStore.getState().activeMailboxId, folderId("Voyages"), [id]));
    await waitFor(() => expect(screen.getAllByTestId("toast").some((x) => x.textContent?.includes("1 message ajouté à « Voyages »"))).toBe(true));
    // le clic synthétique qui suit le relâchement ne change pas la sélection
    fireEvent.click(rowEl(3));
    expect(useStore.getState().selectedId).toBeNull();
    fireEvent.click(rowEl(3));
    expect(useStore.getState().selectedId).toBe(id);
  });

  it("glisser la sélection sur un tag applique le tag à tous les messages", async () => {
    await renderApp();
    const spy = vi.spyOn(mockApi, "setMessageTags");
    fireEvent.click(rowEl(0));
    fireEvent.click(rowEl(1), { metaKey: true });
    const ids = [rowId(0), rowId(1)];
    const tag = sidebarItem("tag", "À traiter");
    fireEvent.pointerDown(rowEl(1), { pointerId: 2, button: 0, clientX: 300, clientY: 200 });
    fireEvent.pointerMove(tag, { pointerId: 2, clientX: 60, clientY: 500 });
    expect(screen.getByTestId("drag-ghost")).toHaveTextContent("2 messages");
    fireEvent.pointerUp(tag, { pointerId: 2, clientX: 60, clientY: 500 });
    await waitFor(() => expect(spy).toHaveBeenCalledWith(useStore.getState().activeMailboxId, ids, [tagId("À traiter")], []));
  });

  it("Échap annule le glisser ; un petit déplacement reste un clic", async () => {
    await renderApp();
    const add = vi.spyOn(mockApi, "addToFolder");
    const folder = sidebarItem("folder", "Voyages");
    fireEvent.pointerDown(rowEl(2), { pointerId: 3, button: 0, clientX: 300, clientY: 200 });
    fireEvent.pointerMove(folder, { pointerId: 3, clientX: 80, clientY: 400 });
    expect(screen.getByTestId("drag-ghost")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByTestId("drag-ghost")).toBeNull();
    fireEvent.pointerUp(folder, { pointerId: 3, clientX: 80, clientY: 400 });
    expect(add).not.toHaveBeenCalled();

    const row = rowEl(4);
    fireEvent.pointerDown(row, { pointerId: 4, button: 0, clientX: 300, clientY: 200 });
    fireEvent.pointerMove(row, { pointerId: 4, clientX: 302, clientY: 201 });
    expect(screen.queryByTestId("drag-ghost")).toBeNull();
    fireEvent.pointerUp(row, { pointerId: 4, clientX: 302, clientY: 201 });
    fireEvent.click(row);
    expect(useStore.getState().selectedId).toBe(Number(row.getAttribute("data-id")));
  });
});

describe("Copie d'adresses et liens", () => {
  it("bouton Copier d'une adresse d'en-tête → presse-papiers + toast « Adresse copiée »", async () => {
    const copy = vi.spyOn(mockApi, "copyText").mockResolvedValue();
    await initStore();
    render(<MessageView />);
    await act(async () => {
      await useStore.getState().runSearch("from:léa annecy has:attachment");
    });
    await act(async () => {
      await useStore.getState().openMessage(useStore.getState().results[0]?.id ?? -1);
    });
    const from = screen.getByTestId("field-from");
    fireEvent.click(within(from).getByRole("button", { name: "Copier l'adresse lea.dubois@gmail.com" }));
    await waitFor(() => expect(copy).toHaveBeenCalledWith("lea.dubois@gmail.com"));
    expect(useStore.getState().toasts.slice(-1)[0]).toMatchObject({ title: "Adresse copiée", message: "lea.dubois@gmail.com" });
    expect(screen.getByTestId("field-to")).toBeInTheDocument();
    expect(screen.getByTestId("field-date")).toBeInTheDocument();
  });

  it("texte brut : mailto copie l'adresse (lien et bouton), http(s) ouvre le navigateur", async () => {
    const copy = vi.spyOn(mockApi, "copyText").mockResolvedValue();
    const open = vi.spyOn(mockApi, "openExternal").mockResolvedValue();
    await initStore();
    render(<MessageView />);
    await act(async () => {
      await useStore.getState().runSearch("subject:migration");
    });
    await act(async () => {
      await useStore.getState().openMessage(useStore.getState().results[0]?.id ?? -1);
    });
    const mail = screen.getByRole("link", { name: "support@dev-collectif.example" });
    expect(fireEvent.click(mail)).toBe(false);
    await waitFor(() => expect(copy).toHaveBeenCalledWith("support@dev-collectif.example"));
    fireEvent.click(screen.getByRole("button", { name: "Copier l'adresse support@dev-collectif.example" }));
    await waitFor(() => expect(copy).toHaveBeenCalledTimes(2));
    expect(fireEvent.click(screen.getByRole("link", { name: "https://doc.rust-lang.org/book/" }))).toBe(false);
    await waitFor(() => expect(open).toHaveBeenCalledWith("https://doc.rust-lang.org/book/"));
  });

  it("événement mailto-requested du backend → copie + toast", async () => {
    const copy = vi.spyOn(mockApi, "copyText").mockResolvedValue();
    let emit: ((address: string) => void) | null = null;
    vi.spyOn(mockApi, "onMailtoRequested").mockImplementation(async (cb) => {
      emit = cb;
      return () => {};
    });
    const off = await connectBackendEvents();
    act(() => emit?.("contact@example.org"));
    await waitFor(() => expect(copy).toHaveBeenCalledWith("contact@example.org"));
    expect(useStore.getState().toasts.slice(-1)[0]?.title).toBe("Adresse copiée");
    off();
  });

  it("volet de lecture : chips des tags et dossiers, « + » ouvre le sélecteur, × retire le tag", async () => {
    await renderApp();
    await act(async () => {
      await useStore.getState().runSearch("subject:annecy");
    });
    const id = useStore.getState().results.find((m) => m.tag_ids.length === 0)?.id ?? -1;
    await act(async () => {
      await useStore.getState().setTags([id], [tagId("Client Atlas")], []);
      await useStore.getState().openMessage(id);
    });
    const view = screen.getByTestId("message-view");
    expect(within(view).getAllByTestId("reader-tag").map((x) => x.textContent)).toEqual(["Client Atlas"]);
    expect(within(view).getAllByTestId("reader-folder").map((x) => x.textContent)).toEqual(["Voyages"]);
    fireEvent.click(within(view).getByTestId("reader-add-tag"));
    expect(await screen.findByTestId("tag-picker")).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId("tag-picker-input"), { key: "Escape" });
    fireEvent.click(within(view).getByRole("button", { name: "Retirer le tag Client Atlas" }));
    await waitFor(() => expect(within(view).queryAllByTestId("reader-tag")).toHaveLength(0));
    fireEvent.click(within(view).getByTestId("reader-folder"));
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('folder:"Voyages"'));
  });
});

describe("Barre latérale : dossiers et tags", () => {
  it("sections avec compteurs, tri selon la langue, libellé Opened masqué, data-testid stables", async () => {
    await renderApp();
    const folders = screen.getByTestId("sidebar-folders");
    expect(within(folders).getByRole("heading", { name: "Dossiers" })).toBeInTheDocument();
    expect(sidebarItem("folder", "Voyages")).toHaveTextContent("Voyages4");
    expect(screen.getAllByTestId("sidebar-tag").map((x) => x.getAttribute("data-name"))).toEqual(["À traiter", "Client Atlas"]);
    expect(sidebarItem("tag", "Client Atlas")).toHaveTextContent("7");
    const labels = screen.getAllByTestId("sidebar-label").map((x) => x.getAttribute("data-label"));
    expect(labels).toContain("Factures");
    expect(labels).not.toContain("Opened");
  });

  it("clic sur un tag ou un dossier → requête tag:\"…\" / folder:\"…\"", async () => {
    await renderApp();
    fireEvent.click(sidebarItem("tag", "Client Atlas"));
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('tag:"Client Atlas"'));
    await waitFor(() => expect(screen.getByTestId("result-count")).toHaveTextContent("7 résultats"));
    expect(sidebarItem("tag", "Client Atlas")).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(sidebarItem("folder", "Voyages"));
    await waitFor(() => expect(screen.getByTestId("result-count")).toHaveTextContent("4 résultats"));
    expect(sidebarItem("folder", "Voyages")).toHaveAttribute("aria-pressed", "true");
  });

  it("création en place d'un tag (grille de couleurs) et erreur de doublon", async () => {
    await renderApp();
    fireEvent.click(screen.getByTestId("new-tag"));
    const input = screen.getByTestId("tag-name-input");
    expect(input).toHaveFocus();
    expect(within(screen.getByTestId("tag-form")).getAllByRole("radio")).toHaveLength(16);
    fireEvent.change(input, { target: { value: "client atlas" } });
    fireEvent.submit(screen.getByTestId("tag-form"));
    expect(await screen.findByRole("alert")).toHaveTextContent("existe déjà");
    fireEvent.change(input, { target: { value: "Perso" } });
    fireEvent.click(screen.getByTestId("color-green"));
    fireEvent.submit(screen.getByTestId("tag-form"));
    await waitFor(() => expect(screen.queryByTestId("tag-form")).toBeNull());
    expect(ann().tags.find((x) => x.name === "Perso")?.color).toBe(5);
    expect(sidebarItem("tag", "Perso")).toBeInTheDocument();
    // Échap annule une création
    fireEvent.click(screen.getByTestId("new-folder"));
    fireEvent.keyDown(screen.getByTestId("folder-name-input"), { key: "Escape" });
    expect(screen.queryByTestId("folder-form")).toBeNull();
  });

  it("renommer un dossier (clic droit) met à jour la requête courante qui le cite", async () => {
    await renderApp();
    fireEvent.click(sidebarItem("folder", "Voyages"));
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('folder:"Voyages"'));
    fireEvent.contextMenu(sidebarItem("folder", "Voyages"), { clientX: 40, clientY: 300 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Renommer" }));
    const input = screen.getByTestId("folder-name-input");
    expect(input).toHaveValue("Voyages");
    fireEvent.change(input, { target: { value: "Vacances" } });
    fireEvent.submit(screen.getByTestId("folder-form"));
    await waitFor(() => expect(sidebarItem("folder", "Vacances")).toBeInTheDocument());
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('folder:"Vacances"'));
    expect(useStore.getState().total).toBe(4);
  });

  it("changer la couleur d'un tag, relancer la recherche d'origine d'un dossier", async () => {
    await renderApp();
    const update = vi.spyOn(mockApi, "updateTag");
    fireEvent.contextMenu(sidebarItem("tag", "Client Atlas"), { clientX: 40, clientY: 400 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Changer la couleur" }));
    expect(screen.getByRole("menuitemcheckbox", { name: "Indigo" })).toHaveAttribute("aria-checked", "true");
    fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "Vert" }));
    await waitFor(() => expect(update).toHaveBeenCalledWith(useStore.getState().activeMailboxId, tagId("Client Atlas"), { color: 5 }));
    fireEvent.contextMenu(sidebarItem("folder", "Voyages"), { clientX: 40, clientY: 300 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Relancer la recherche d'origine" }));
    await waitFor(() => expect(useStore.getState().activeQuery).toBe("subject:annecy"));
  });

  it("renommer un tag : « Relancer la recherche d'origine » utilise la requête mémorisée réécrite", async () => {
    const [mb] = await mockApi.listMailboxes();
    if (!mb) throw new Error("mailbox attendue");
    await mockApi.createFolder(mb.id, "Suivi Atlas", '-tag:"client atlas" subject:annecy');
    await renderApp();
    fireEvent.contextMenu(sidebarItem("tag", "Client Atlas"), { clientX: 40, clientY: 400 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Renommer" }));
    fireEvent.change(screen.getByTestId("tag-name-input"), { target: { value: "Atlas SA" } });
    fireEvent.submit(screen.getByTestId("tag-form"));
    await waitFor(() => expect(sidebarItem("tag", "Atlas SA")).toBeInTheDocument());
    expect(ann().folders.find((f) => f.name === "Suivi Atlas")?.query).toBe('-tag:"Atlas SA" subject:annecy');
    fireEvent.contextMenu(sidebarItem("folder", "Suivi Atlas"), { clientX: 40, clientY: 300 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Relancer la recherche d'origine" }));
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('-tag:"Atlas SA" subject:annecy'));
    await waitFor(() => expect(useStore.getState().searchStatus).toBe("ready"));
    // le nouveau nom est connu : pas d'avertissement « Tag inconnu »
    expect(useStore.getState().warnings).toEqual([]);
  });

  it("supprimer un tag demande confirmation et le retire des messages", async () => {
    await renderApp();
    const id = tagId("Client Atlas");
    fireEvent.contextMenu(sidebarItem("tag", "Client Atlas"), { clientX: 40, clientY: 400 });
    fireEvent.click(screen.getByRole("menuitem", { name: "Supprimer…" }));
    const dialog = screen.getByTestId("confirm-dialog");
    expect(dialog).toHaveTextContent("Supprimer le tag « Client Atlas » ?");
    expect(dialog).toHaveTextContent("Il sera retiré de 7 messages.");
    fireEvent.click(within(dialog).getByTestId("confirm-delete"));
    await waitFor(() => expect(screen.queryByTestId("confirm-dialog")).toBeNull());
    expect(screen.getAllByTestId("sidebar-tag").map((x) => x.getAttribute("data-name"))).toEqual(["À traiter"]);
    expect(useStore.getState().results.some((m) => m.tag_ids.includes(id))).toBe(false);
  });
});

describe("Enregistrer une recherche dans un dossier", () => {
  it("absent sans requête ; « Nouveau dossier… » propose la requête comme nom et ajoute tous les résultats", async () => {
    await renderApp();
    expect(screen.queryByTestId("save-to-folder")).toBeNull();
    await act(async () => {
      await useStore.getState().runSearch("has:attachment");
    });
    const total = useStore.getState().total;
    fireEvent.click(screen.getByTestId("save-to-folder"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Nouveau dossier…" }));
    const dialog = await screen.findByTestId("name-dialog");
    expect(within(dialog).getByTestId("name-input")).toHaveValue("has:attachment");
    expect(dialog).toHaveTextContent(`Les ${total} résultats de « has:attachment » y seront ajoutés.`);
    fireEvent.change(within(dialog).getByTestId("name-input"), { target: { value: "Avec PJ" } });
    fireEvent.click(within(dialog).getByTestId("name-submit"));
    await waitFor(() => expect(ann().folders.find((f) => f.name === "Avec PJ")).toMatchObject({ count: total, query: "has:attachment" }));
    expect(useStore.getState().results.every((m) => m.folder_ids.includes(folderId("Avec PJ")))).toBe(true);
  });

  it("dossier existant → add_search_to_folder avec la requête courante", async () => {
    await renderApp();
    const spy = vi.spyOn(mockApi, "addSearchToFolder");
    await act(async () => {
      await useStore.getState().runSearch("from:julien");
    });
    fireEvent.click(screen.getByTestId("save-to-folder"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Voyages" }));
    await waitFor(() => expect(spy).toHaveBeenCalledWith(useStore.getState().activeMailboxId, folderId("Voyages"), "from:julien"));
    await waitFor(() => expect(screen.getAllByTestId("toast").some((x) => x.textContent?.includes("enregistrés dans « Voyages »"))).toBe(true));
  });
});

describe("Barre latérale : progression", () => {
  const progress = (phase: string, read: number): IndexingProgress => ({
    mailbox_id: "",
    phase: phase as IndexingProgress["phase"],
    bytes_read: read,
    total_bytes: 100,
    messages: 10,
    errors: 0,
    elapsed_ms: 1,
    message: null,
  });

  it("mailbox prête en réindexation : progression affichée, toujours consultable", async () => {
    await renderApp();
    const mb = useStore.getState().mailboxes[0] as MailboxInfo;
    act(() => useStore.getState().applyProgress({ ...progress("indexing", 50), mailbox_id: mb.id }));
    const item = screen.getByTestId("sidebar-mailbox");
    expect(item).toHaveAttribute("data-status", "ready");
    expect(item).toHaveTextContent("Réindexation… 50 %");
    expect(within(item).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "50");
    expect(screen.getByTestId("message-list")).toBeInTheDocument();
  });

  it("phase « queued » : « En attente »", async () => {
    await renderApp();
    const mb = useStore.getState().mailboxes[0] as MailboxInfo;
    act(() => useStore.setState({ mailboxes: [{ ...mb, status: "indexing", progress: { ...progress("queued", 0), mailbox_id: mb.id } }] }));
    expect(screen.getByTestId("mailbox-queued")).toHaveTextContent("En attente");
  });

  it("le mock réindexe une mailbox prête sans la rendre indisponible", async () => {
    vi.useFakeTimers();
    try {
      const [mb] = await mockApi.listMailboxes();
      const info = await mockApi.reindexMailbox(mb?.id ?? "");
      expect(info.status).toBe("ready");
      expect(info.progress).not.toBeNull();
      expect((await mockApi.search(info.id, "", 0, 5)).total).toBe(45);
      await vi.advanceTimersByTimeAsync(3500);
      const [after] = await mockApi.listMailboxes();
      expect(after?.status).toBe("ready");
      expect(after?.progress).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Aide", () => {
  it("liste les opérateurs tag: et folder:", async () => {
    await renderApp();
    fireEvent.click(screen.getByTestId("help-button"));
    const table = within(screen.getByTestId("help-dialog")).getByRole("table");
    expect(table).toHaveTextContent('tag:"Client Atlas"');
    expect(table).toHaveTextContent("folder:Voyages");
  });
});

describe("Revue v0.2 : dialogues, menus et erreurs", () => {
  it("« Nouveau dossier… » depuis un tag de la barre latérale propose un nom accepté tel quel", async () => {
    await renderApp();
    fireEvent.click(sidebarItem("tag", "À traiter"));
    await waitFor(() => expect(useStore.getState().activeQuery).toBe('tag:"À traiter"'));
    await waitFor(() => expect(screen.getByTestId("save-to-folder")).toBeInTheDocument());
    const total = useStore.getState().total;
    fireEvent.click(screen.getByTestId("save-to-folder"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Nouveau dossier…" }));
    const dialog = await screen.findByTestId("name-dialog");
    expect(within(dialog).getByTestId("name-input")).toHaveValue("À traiter");
    fireEvent.click(within(dialog).getByTestId("name-submit"));
    await waitFor(() => expect(screen.queryByTestId("name-dialog")).toBeNull());
    expect(ann().folders.find((f) => f.name === "À traiter")).toMatchObject({ count: total, query: 'tag:"À traiter"' });
  });

  it("erreurs de validation traduites dans l'interface anglaise", async () => {
    setLang("en");
    await renderApp();
    fireEvent.click(screen.getByTestId("new-tag"));
    fireEvent.change(screen.getByTestId("tag-name-input"), { target: { value: "client atlas" } });
    fireEvent.submit(screen.getByTestId("tag-form"));
    expect(await screen.findByRole("alert")).toHaveTextContent("A tag named “client atlas” already exists");
    fireEvent.change(screen.getByTestId("tag-name-input"), { target: { value: 'a"b' } });
    fireEvent.submit(screen.getByTestId("tag-form"));
    await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("The name cannot contain quotation marks"));
  });

  it("dialogue modal : Tab boucle dans le dialogue, Échap ferme même si le focus en est sorti", async () => {
    await renderApp();
    act(() => useStore.getState().openDialog({ kind: "new-tag", ids: [] }));
    const dialog = await screen.findByTestId("name-dialog");
    const input = within(dialog).getByTestId("name-input");
    expect(input).toHaveFocus();
    fireEvent.change(input, { target: { value: "X" } });
    const submit = within(dialog).getByTestId("name-submit");
    submit.focus();
    fireEvent.keyDown(submit, { key: "Tab" });
    expect(input).toHaveFocus();
    fireEvent.keyDown(input, { key: "Tab", shiftKey: true });
    expect(submit).toHaveFocus();
    // focus perdu (clic sur une zone non focalisable) : Tab revient dans le dialogue
    (document.activeElement as HTMLElement).blur();
    fireEvent.keyDown(document.body, { key: "Tab" });
    expect(dialog.contains(document.activeElement)).toBe(true);
    // aucun raccourci global derrière le modal, Échap le ferme
    (document.activeElement as HTMLElement).blur();
    const before = useStore.getState().selectedId;
    fireEvent.keyDown(document.body, { key: "j" });
    expect(useStore.getState().selectedId).toBe(before);
    fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("name-dialog")).toBeNull());
  });

  it("création réussie mais assignation en échec : un nouvel essai n'assigne que", async () => {
    await renderApp();
    const create = vi.spyOn(mockApi, "createTag");
    const assign = vi
      .spyOn(mockApi, "setMessageTags")
      .mockRejectedValueOnce({ kind: "index", message: "index: la mailbox « Boîte » n'est pas prête (stale)" });
    const id = rowId(0);
    act(() => useStore.getState().openDialog({ kind: "new-tag", ids: [id] }));
    const dialog = await screen.findByTestId("name-dialog");
    fireEvent.change(within(dialog).getByTestId("name-input"), { target: { value: "Relance" } });
    fireEvent.click(within(dialog).getByTestId("name-submit"));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "« Relance » a été créé, mais n'a pas pu être appliqué : La boîte mail « Boîte » n'est pas prête",
    );
    expect(within(dialog).getByTestId("name-input")).toHaveAttribute("readonly");
    expect(within(dialog).getByTestId("name-submit")).toHaveTextContent("Réessayer");
    fireEvent.click(within(dialog).getByTestId("name-submit"));
    await waitFor(() => expect(screen.queryByTestId("name-dialog")).toBeNull());
    expect(create).toHaveBeenCalledTimes(1);
    expect(assign).toHaveBeenCalledTimes(2);
    expect(useStore.getState().results.find((m) => m.id === id)?.tag_ids).toContain(tagId("Relance"));
  });

  it("menu contextuel d'une ligne au clavier : Maj+F10, touche Menu, contextmenu sur la liste", async () => {
    await renderApp();
    const list = screen.getByTestId("message-list");
    list.focus();
    fireEvent.keyDown(list, { key: "j" });
    await waitFor(() => expect(useStore.getState().detailStatus).toBe("ready"));
    const id = useStore.getState().selectedId;
    expect(id).not.toBeNull();
    fireEvent.keyDown(list, { key: "F10", shiftKey: true });
    const menu = screen.getByRole("menu", { name: "Actions pour 1 message" });
    expect(menu.contains(document.activeElement)).toBe(true);
    fireEvent.keyDown(menu, { key: "Escape" });
    expect(screen.queryByTestId("context-menu")).toBeNull();
    expect(list).toHaveFocus();
    fireEvent.keyDown(list, { key: "ContextMenu" });
    expect(screen.getByTestId("context-menu")).toBeInTheDocument();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    // contextmenu clavier natif (cible = la liste focalisée) : menu de la ligne, menu natif empêché
    const ev = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    act(() => {
      list.dispatchEvent(ev);
    });
    expect(ev.defaultPrevented).toBe(true);
    fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitem", { name: "Ajouter au dossier" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Voyages" }));
    await waitFor(() => expect(useStore.getState().results.find((m) => m.id === id)?.folder_ids).toContain(folderId("Voyages")));
    // le sélecteur de tags (t) rend lui aussi le focus à la liste
    list.focus();
    fireEvent.keyDown(list, { key: "t" });
    expect(screen.getByTestId("tag-picker-input")).toHaveFocus();
    fireEvent.keyDown(screen.getByTestId("tag-picker-input"), { key: "Escape" });
    expect(screen.queryByTestId("tag-picker")).toBeNull();
    expect(list).toHaveFocus();
  });

  it("les menus et le sélecteur de tags se ferment quand on fait défiler derrière eux", async () => {
    await renderApp();
    fireEvent.contextMenu(rowEl(0), { clientX: 100, clientY: 100 });
    const menu = screen.getByTestId("context-menu");
    fireEvent.wheel(within(menu).getAllByRole("menuitem")[0] as HTMLElement);
    expect(screen.getByTestId("context-menu")).toBeInTheDocument();
    fireEvent.wheel(screen.getByTestId("message-list"));
    expect(screen.queryByTestId("context-menu")).toBeNull();
    act(() => useStore.getState().openTagPicker({ ids: [rowId(0)], x: 100, y: 100 }));
    fireEvent.wheel(screen.getByTestId("tag-picker-input"));
    expect(screen.getByTestId("tag-picker")).toBeInTheDocument();
    fireEvent.wheel(screen.getByTestId("message-list"));
    expect(screen.queryByTestId("tag-picker")).toBeNull();
  });
});

describe("Mailbox obsolète : motif réel affiché", () => {
  it("format d'index, indexation incomplète, index illisible, fichier modifié", async () => {
    await initStore();
    const base = useStore.getState().mailboxes[0] as MailboxInfo;
    const cases: Array<[string, RegExp, string]> = [
      ["Format d'index obsolète", /version précédente/, "Index à reconstruire"],
      ["Indexation incomplète", /ne s'est pas terminée/, "Index à reconstruire"],
      ["Index illisible", /illisible/, "Index à reconstruire"],
      ["Fichier modifié depuis l'indexation", /Le fichier a été modifié/, "Fichier modifié"],
    ];
    for (const [message, panel, badge] of cases) {
      const mb: MailboxInfo = { ...base, status: "stale", status_message: message };
      const view = render(<MailboxState mailbox={mb} />);
      expect(screen.getByTestId("mailbox-state")).toHaveTextContent(panel);
      view.unmount();
      act(() => useStore.setState({ mailboxes: [mb] }));
      const side = render(<Sidebar />);
      expect(screen.getByText(badge)).toBeInTheDocument();
      side.unmount();
    }
  });
});
