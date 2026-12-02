import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { mockApi, resetMock } from "../api/mock";
import { setLang } from "../i18n";
import { resetStore, useStore } from "../store";

beforeEach(() => {
  setLang("en");
  resetMock();
  resetStore();
});

afterEach(() => {
  vi.restoreAllMocks();
  setLang("en");
});

async function renderApp() {
  render(<App />);
  await screen.findByTestId("message-list");
  await waitFor(() => expect(useStore.getState().searchStatus).toBe("ready"));
}

function openPanel() {
  fireEvent.click(screen.getByTestId("settings-button"));
  return screen.getByTestId("settings-dialog");
}

describe("Settings panel", () => {
  it("opens from the gear button of the top bar, with the language options", async () => {
    await renderApp();
    const button = screen.getByTestId("settings-button");
    expect(button).toHaveAccessibleName("Settings");
    const dialog = openPanel();
    expect(dialog).toHaveAttribute("role", "dialog");
    expect(within(dialog).getByRole("heading", { name: "Settings" })).toBeInTheDocument();
    const group = within(dialog).getByRole("radiogroup", { name: "Language" });
    const radios = within(group).getAllByRole("radio");
    expect(radios.map((r) => r.closest("label")?.textContent)).toEqual(["System default (English)", "English", "Français"]);
    expect(within(group).getByRole("radio", { name: "System default (English)" })).toBeChecked();
    // the selected option takes the focus
    expect(within(group).getByRole("radio", { name: "System default (English)" })).toHaveFocus();
  });

  it("the system option names the OS language", async () => {
    vi.spyOn(navigator, "language", "get").mockReturnValue("fr-FR");
    window.localStorage.setItem("mbox-viewer.settings", JSON.stringify({ language: "en" }));
    await act(async () => {
      await useStore.getState().loadSettings();
    });
    await renderApp();
    const dialog = openPanel();
    expect(within(dialog).getByRole("radio", { name: "System default (Français)" })).not.toBeChecked();
    expect(within(dialog).getByRole("radio", { name: "English" })).toBeChecked();
  });

  it("choosing Français re-renders the whole UI in French at once and persists the choice", async () => {
    await renderApp();
    const save = vi.spyOn(mockApi, "setSettings");
    const dialog = openPanel();
    fireEvent.click(within(dialog).getByRole("radio", { name: "Français" }));

    // the panel itself, the top bar, the search box and the sidebar follow immediately
    expect(within(dialog).getByRole("heading", { name: "Paramètres" })).toBeInTheDocument();
    expect(within(dialog).getByRole("radiogroup", { name: "Langue" })).toBeInTheDocument();
    expect(screen.getByTestId("settings-button")).toHaveAccessibleName("Paramètres");
    expect(screen.getByTestId("search-input")).toHaveAttribute("placeholder", "Rechercher dans les messages");
    expect(screen.getByRole("heading", { name: "Libellés" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Boîtes mail" })).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("fr");
    await waitFor(() => expect(save).toHaveBeenCalledWith({ language: "fr" }));
    expect(useStore.getState().settings).toEqual({ language: "fr" });
    expect(await mockApi.getSettings()).toEqual({ language: "fr" });

    fireEvent.click(within(dialog).getByRole("radio", { name: "English" }));
    expect(screen.getByTestId("search-input")).toHaveAttribute("placeholder", "Search mail");
    expect(screen.getByRole("heading", { name: "Labels" })).toBeInTheDocument();
    expect(document.documentElement.lang).toBe("en");
  });

  it("search warning chips and dates follow the language without a new search", async () => {
    await renderApp();
    await act(async () => {
      await useStore.getState().runSearch("foo:bar");
    });
    expect(screen.getByTestId("search-warnings")).toHaveTextContent("Unknown operator “foo:” (searched as text)");
    const search = vi.spyOn(mockApi, "search");
    const firstDate = () => screen.getAllByTestId("message-row")[0]?.querySelector("time")?.getAttribute("title") ?? "";
    await act(async () => {
      await useStore.getState().runSearch("");
    });
    const englishDate = firstDate();
    await act(async () => {
      await useStore.getState().runSearch("foo:bar");
    });
    search.mockClear();
    const dialog = openPanel();
    fireEvent.click(within(dialog).getByRole("radio", { name: "Français" }));
    expect(screen.getByTestId("search-warnings")).toHaveTextContent("Opérateur inconnu « foo: » (recherché comme texte)");
    expect(search).not.toHaveBeenCalled();
    fireEvent.keyDown(dialog, { key: "Escape" });
    await act(async () => {
      await useStore.getState().runSearch("");
    });
    expect(firstDate()).not.toBe(englishDate);
  });

  it("Escape closes the panel and gives the focus back to the gear button", async () => {
    await renderApp();
    const button = screen.getByTestId("settings-button");
    button.focus();
    const dialog = openPanel();
    fireEvent.keyDown(within(dialog).getByRole("radio", { name: "English" }), { key: "Escape" });
    expect(screen.queryByTestId("settings-dialog")).toBeNull();
    expect(button).toHaveFocus();
  });

  it("the close button and a click on the backdrop close the panel", async () => {
    await renderApp();
    let dialog = openPanel();
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.queryByTestId("settings-dialog")).toBeNull();
    dialog = openPanel();
    const backdrop = dialog.parentElement;
    if (!backdrop) throw new Error("backdrop expected");
    fireEvent.mouseDown(backdrop);
    expect(screen.queryByTestId("settings-dialog")).toBeNull();
  });

  it("Tab stays inside the panel (focus trap)", async () => {
    await renderApp();
    const dialog = openPanel();
    const close = within(dialog).getByRole("button", { name: "Close" });
    const last = within(dialog).getByRole("checkbox", { name: "Always show remote images" });
    last.focus();
    fireEvent.keyDown(last, { key: "Tab" });
    expect(close).toHaveFocus();
    close.focus();
    fireEvent.keyDown(close, { key: "Tab", shiftKey: true });
    expect(last).toHaveFocus();
  });

  it("opens on the open-settings event of the native menu", async () => {
    let fire: (() => void) | null = null;
    vi.spyOn(mockApi, "onOpenSettings").mockImplementation(async (cb) => {
      fire = cb;
      return () => {
        fire = null;
      };
    });
    await renderApp();
    expect(screen.queryByTestId("settings-dialog")).toBeNull();
    act(() => (fire as (() => void) | null)?.());
    expect(screen.getByTestId("settings-dialog")).toBeInTheDocument();
  });

  it("lists the reading preferences, kept in step with the top bar", async () => {
    await renderApp();
    const dialog = openPanel();
    const pane = within(dialog).getByRole("checkbox", { name: "Show the reading pane" });
    const images = within(dialog).getByRole("checkbox", { name: "Always show remote images" });
    expect(pane).toBeChecked();
    expect(images).not.toBeChecked();
    fireEvent.click(pane);
    expect(useStore.getState().readerVisible).toBe(false);
    expect(screen.getByTestId("toggle-reader")).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(images);
    expect(useStore.getState().showRemoteImages).toBe(true);
  });
});
