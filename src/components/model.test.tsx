import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { mockApi, mockModel, resetMock } from "../api/mock";
import { MOCK_MODEL_DIR, type MockModelPreset } from "../api/mockModel";
import { setLang, t } from "../i18n";
import { resetStore, useStore } from "../store";

beforeEach(() => setLang("en"));

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  setLang("en");
  resetMock();
  resetStore();
});

async function renderApp(model?: MockModelPreset) {
  resetMock({ model });
  resetStore();
  render(<App />);
  await screen.findByTestId("message-list");
  await waitFor(() => expect(useStore.getState().searchStatus).toBe("ready"));
}

/** Runs the simulated download of the mock (about 1.4 s) to its end, before any toast expires. */
async function finishDownload() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(2000);
  });
}

function openSettings() {
  fireEvent.click(screen.getByTestId("settings-button"));
  return screen.getByTestId("model-section");
}

describe("startup proposal of the local model (local model)", () => {
  it("shows the size, the data folder and the privacy sentence, with Install, Not now and Never", async () => {
    await renderApp("ask");
    const dialog = await screen.findByTestId("model-prompt");
    expect(dialog).toHaveAttribute("role", "dialog");
    expect(within(dialog).getByRole("heading", { name: "Search your mail by meaning?" })).toBeInTheDocument();
    expect(within(dialog).getByTestId("model-prompt-size")).toHaveTextContent(/that you download once: 149 MB\.$/);
    const privacy = within(dialog).getByTestId("model-prompt-privacy");
    // model_dir is null until the model is installed: the app data folder is named instead
    expect(privacy).toHaveTextContent("The model is saved in the app data folder on this computer.");
    expect(privacy).toHaveTextContent(
      "Apart from the images you choose to show, this download is the only connection Mbox Viewer makes on its own, and it starts only when you click Install.",
    );
    expect(within(dialog).getByTestId("model-prompt-after")).toHaveTextContent(
      "After the download, Mbox Viewer prepares your mailboxes in the background. This uses about 28 MB of disk space per 100,000 messages. You can remove the model at any time in Settings.",
    );
    expect(within(dialog).getAllByRole("button").map((b) => b.textContent)).toEqual(["Never", "Not now", "Install"]);
    expect(within(dialog).getByTestId("model-install")).toHaveFocus();
  });

  it("names the model folder when the backend gives it", async () => {
    resetMock({ model: "ask" });
    resetStore();
    const status = await mockApi.getModelStatus();
    vi.spyOn(mockApi, "getModelStatus").mockResolvedValue({ ...status, model_dir: MOCK_MODEL_DIR });
    render(<App />);
    expect(await screen.findByTestId("model-prompt-privacy")).toHaveTextContent(`The model is saved in ${MOCK_MODEL_DIR} on this computer.`);
  });

  it("after a 404 on the usual copy, offers the original model with its size, then downloads it", async () => {
    await renderApp("ask");
    const dialog = await screen.findByTestId("model-prompt");
    vi.useFakeTimers();
    mockModel.failNext("model_download_failed", { error: "HTTP 404" }, true);
    await act(async () => {
      fireEvent.click(within(dialog).getByTestId("model-install"));
    });
    await finishDownload();
    // download_bytes is now the size of the original model: the model itself is still 149 MB
    expect(useStore.getState().modelStatus?.download_bytes).toBe(530_977_691);
    expect(within(dialog).getByTestId("model-fallback")).toHaveTextContent(
      "The usual copy of the model is no longer available. Mbox Viewer can download the original model instead: 531 MB. It converts it on your computer to the same 149 MB model.",
    );
    expect(within(dialog).getByTestId("model-prompt-size")).toHaveTextContent(/that you download once: 149 MB\.$/);
    const button = within(dialog).getByTestId("model-install");
    expect(button).toHaveTextContent("Download");
    await act(async () => {
      fireEvent.click(button);
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(250);
    });
    expect(within(dialog).getByTestId("model-progress-text")).toHaveTextContent(/of 531 MB\.$/);
    await finishDownload();
    expect(screen.queryByTestId("model-prompt")).toBeNull();
    expect(useStore.getState().modelStatus?.state).toBe("installed");
  });

  it("never claims to be the only network connection without naming the images (en and fr)", async () => {
    for (const lang of ["en", "fr"] as const) {
      setLang(lang);
      for (const text of [t("model.prompt.body2", { path: "/x" }), t("model.prompt.body2NoPath")]) {
        expect(text).not.toMatch(/only network connection|seule connexion réseau/);
        expect(text).toMatch(lang === "en" ? /^.*Apart from the images you choose to show, this download is the only connection Mbox Viewer makes on its own/ : /En dehors des images que vous choisissez d'afficher, ce téléchargement est la seule connexion que Mbox Viewer établit de lui-même/);
      }
    }
  });

  it("a cancelled download of the original model offers it again at its size, and the model stays 149 MB", async () => {
    await renderApp("ask");
    const dialog = await screen.findByTestId("model-prompt");
    vi.useFakeTimers();
    mockModel.failNext("model_download_failed", { error: "HTTP 404" }, true);
    await act(async () => {
      fireEvent.click(within(dialog).getByTestId("model-install"));
    });
    await finishDownload();
    await act(async () => {
      fireEvent.click(within(dialog).getByTestId("model-install"));
    });
    await act(async () => {
      fireEvent.click(within(dialog).getByTestId("model-cancel"));
    });
    expect(useStore.getState().modelStatus).toMatchObject({ state: "not_installed", fallback_available: true, download_bytes: 148_708_079 });
    expect(within(dialog).getByTestId("model-prompt-size")).toHaveTextContent(/that you download once: 149 MB\.$/);
    expect(within(dialog).getByTestId("model-install")).toHaveAttribute("data-action", "fallback");
    expect(within(dialog).getByTestId("model-fallback")).toHaveTextContent("instead: 531 MB.");
  });

  it("is not shown when the proposal is off (default of the mock)", async () => {
    await renderApp();
    expect(screen.queryByTestId("model-prompt")).toBeNull();
    expect(screen.queryByTestId("semantic-toggle")).toBeNull();
  });

  it("Install: progress bar and Cancel, then the dialog closes and the Meaning toggle appears", async () => {
    await renderApp("ask");
    const dialog = await screen.findByTestId("model-prompt");
    vi.useFakeTimers();
    await act(async () => {
      fireEvent.click(within(dialog).getByTestId("model-install"));
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(450);
    });
    const bar = within(dialog).getByRole("progressbar", { name: "Download of the model" });
    expect(Number(bar.getAttribute("aria-valuenow"))).toBeGreaterThan(0);
    expect(within(dialog).getByTestId("model-progress-text")).toHaveTextContent(/^Downloading: \d+ MB of 149 MB\.$/);
    expect(within(dialog).getByTestId("model-cancel")).toHaveFocus();
    expect(within(dialog).queryByTestId("model-install")).toBeNull();
    expect(screen.queryByTestId("semantic-toggle")).toBeNull();
    await finishDownload();
    expect(screen.queryByTestId("model-prompt")).toBeNull();
    expect(screen.getByTestId("semantic-toggle")).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByText("The meaning search model is installed. Turn on Meaning in the search bar to use it.")).toBeInTheDocument();
  });

  it("Cancel stops the download and offers Install again", async () => {
    await renderApp("ask");
    const dialog = await screen.findByTestId("model-prompt");
    vi.useFakeTimers();
    await act(async () => {
      fireEvent.click(within(dialog).getByTestId("model-install"));
    });
    await act(async () => {
      fireEvent.click(within(dialog).getByTestId("model-cancel"));
    });
    expect(within(dialog).getByTestId("model-install")).toHaveTextContent("Install");
    expect(within(dialog).queryByRole("progressbar")).toBeNull();
    expect(useStore.getState().modelStatus?.state).toBe("not_installed");
  });

  it("a failed download shows its translated error with its code, and Try again", async () => {
    await renderApp("ask");
    const dialog = await screen.findByTestId("model-prompt");
    vi.useFakeTimers();
    mockModel.failNext("model_checksum_mismatch", { file: "tokenizer.json" });
    await act(async () => {
      fireEvent.click(within(dialog).getByTestId("model-install"));
    });
    await finishDownload();
    const error = within(dialog).getByTestId("model-error");
    expect(error).toHaveAttribute("data-code", "model_checksum_mismatch");
    // the coded message already names the failure: no "The installation failed:" in front of it
    expect(error).toHaveTextContent(/^The downloaded file tokenizer\.json is not the expected one, so nothing was installed\.$/);
    expect(within(dialog).getByTestId("model-install")).toHaveTextContent("Try again");
  });

  it("an install refused at once (disk full) shows the coded error", async () => {
    await renderApp("ask");
    vi.spyOn(mockApi, "installModel").mockRejectedValue({
      kind: "other",
      code: "model_not_enough_disk_space",
      params: { needed: "156143483", available: "52000000" },
      message: "Not enough disk space to install the meaning search model: 156143483 needed, 52000000 available",
    });
    const dialog = await screen.findByTestId("model-prompt");
    fireEvent.click(within(dialog).getByTestId("model-install"));
    const error = await within(dialog).findByTestId("model-error");
    expect(error).toHaveAttribute("data-code", "model_not_enough_disk_space");
    expect(error).toHaveTextContent("156.1 MB needed, 52.0 MB available");
  });

  it("Never closes it and stores the choice; Not now closes it", async () => {
    await renderApp("ask");
    fireEvent.click(within(await screen.findByTestId("model-prompt")).getByTestId("model-never"));
    await waitFor(() => expect(screen.queryByTestId("model-prompt")).toBeNull());
    await waitFor(async () => expect((await mockApi.getModelStatus()).prompt).toBe("never"));

    resetMock({ model: "ask" });
    resetStore();
    await act(async () => {
      await useStore.getState().init();
    });
    fireEvent.click(within(await screen.findByTestId("model-prompt")).getByTestId("model-later"));
    expect(screen.queryByTestId("model-prompt")).toBeNull();
    expect((await mockApi.getModelStatus()).prompt).toBe("ask");
  });

  it("in French", async () => {
    setLang("fr");
    await renderApp("ask");
    const dialog = await screen.findByTestId("model-prompt");
    expect(within(dialog).getByRole("heading", { name: "Rechercher dans vos messages par le sens ?" })).toBeInTheDocument();
    expect(within(dialog).getByTestId("model-prompt-size")).toHaveTextContent(/à télécharger une seule fois : 149 Mo\.$/);
    expect(within(dialog).getAllByRole("button").map((b) => b.textContent)).toEqual(["Jamais", "Plus tard", "Installer"]);
  });
});

describe("settings section of the local model (local model)", () => {
  it("not installed: size, Install with progress, then the installed date and Remove", async () => {
    await renderApp();
    vi.useFakeTimers();
    const section = openSettings();
    expect(within(section).getByText("Local model")).toBeInTheDocument();
    expect(within(section).getByTestId("model-status-line")).toHaveTextContent("Not installed. The download is 149 MB.");
    expect(within(section).queryByTestId("model-folder")).toBeNull();
    expect(within(section).getByText(/potion-multilingual-128M by The Minish Lab \(MIT licence\)/)).toBeInTheDocument();
    await act(async () => {
      fireEvent.click(within(section).getByTestId("model-settings-install"));
    });
    expect(within(section).getByRole("progressbar")).toBeInTheDocument();
    expect(within(section).getByTestId("model-settings-cancel")).toBeInTheDocument();
    await finishDownload();
    expect(within(section).getByTestId("model-status-line")).toHaveTextContent(/^Installed on .+\. The model uses 149 MB in the app data folder\.$/);
    expect(within(section).queryByTestId("model-settings-install")).toBeNull();
    expect(within(section).getByTestId("model-remove")).toBeInTheDocument();
    expect(within(section).getByTestId("model-folder")).toHaveTextContent(`The model is stored in ${MOCK_MODEL_DIR}.`);
  });

  it("Remove asks first, then removes the model and hides the toggle", async () => {
    await renderApp("installed");
    expect(screen.getByTestId("semantic-toggle")).toBeInTheDocument();
    const section = openSettings();
    fireEvent.click(within(section).getByTestId("model-remove"));
    const confirm = within(section).getByTestId("model-remove-confirm");
    expect(confirm).toHaveTextContent("Remove the model and the prepared data of every mailbox?");
    // Escape backs out of the confirmation only
    fireEvent.keyDown(within(confirm).getByRole("button", { name: "Cancel" }), { key: "Escape" });
    expect(within(section).queryByTestId("model-remove-confirm")).toBeNull();
    expect(screen.getByTestId("settings-dialog")).toBeInTheDocument();
    fireEvent.click(within(section).getByTestId("model-remove"));
    fireEvent.click(within(section).getByTestId("model-remove-yes"));
    await waitFor(() => expect(within(section).getByTestId("model-status-line")).toHaveTextContent("Not installed."));
    expect(screen.queryByTestId("semantic-toggle")).toBeNull();
  });

  it("an unreadable model offers Download again (reinstall_model)", async () => {
    resetMock({ model: "installed" });
    const status = await mockApi.getModelStatus();
    vi.spyOn(mockApi, "getModelStatus").mockResolvedValue({
      ...status,
      state: "failed",
      error: {
        kind: "other",
        code: "model_unreadable",
        params: {},
        message: "The meaning search model cannot be read: download it again in Settings",
      },
    });
    const reinstall = vi.spyOn(mockApi, "reinstallModel");
    await renderApp("installed");
    const section = openSettings();
    expect(within(section).getByTestId("model-error")).toHaveTextContent(
      /^The meaning search model can't be read\. Download it again in Settings\.$/,
    );
    const button = within(section).getByTestId("model-settings-install");
    expect(button).toHaveTextContent("Download again");
    fireEvent.click(button);
    await waitFor(() => expect(reinstall).toHaveBeenCalledTimes(1));
  });

  it("the startup proposal checkbox calls set_model_prompt", async () => {
    await renderApp();
    const spy = vi.spyOn(mockApi, "setModelPrompt");
    const section = openSettings();
    const box = within(section).getByRole("checkbox", { name: "Suggest the installation at startup" });
    expect(box).not.toBeChecked();
    fireEvent.click(box);
    await waitFor(() => expect(box).toBeChecked());
    expect(spy).toHaveBeenCalledWith("ask");
    fireEvent.click(box);
    await waitFor(() => expect(box).not.toBeChecked());
    expect(spy).toHaveBeenLastCalledWith("never");
  });

  it("shows how many mailboxes are prepared and the live progress of the running one", async () => {
    await renderApp("installed");
    const [first] = useStore.getState().mailboxes;
    const second = { ...first, id: "0123456789abcdef" };
    const section = openSettings();
    // no mailbox carries preparation data: no line
    expect(within(section).queryByTestId("model-preparation")).toBeNull();
    act(() => {
      useStore.getState().applyMailboxUpdate({
        ...first,
        semantic: { state: "ready", done: first.message_count, total: first.message_count, failed: 0, reason: null },
      });
      useStore.getState().applyMailboxUpdate({
        ...second,
        name: "Inbox",
        semantic: { state: "running", done: 0, total: 50000, failed: 0, reason: null },
      });
      useStore.getState().applyEmbeddingProgress({ mailbox_id: second.id, phase: "embedding", done: 12000, total: 50000 });
    });
    const preparation = within(section).getByTestId("model-preparation");
    expect(preparation).toHaveTextContent("Prepared: 1 of 2 mailboxes.");
    expect(preparation).toHaveTextContent("Inbox: 12,000 of 50,000 messages.");
    act(() => {
      useStore.getState().applyEmbeddingProgress({ mailbox_id: second.id, phase: "done", done: 50000, total: 50000 });
      useStore.getState().applyMailboxUpdate({
        ...second,
        name: "Inbox",
        semantic: { state: "ready", done: 50000, total: 50000, failed: 0, reason: null },
      });
    });
    expect(within(section).getByTestId("model-preparation")).toHaveTextContent(/^Prepared: 2 of 2 mailboxes\.$/);
  });

  it("names a mailbox whose preparation stopped, in French too", async () => {
    await renderApp("installed");
    const [first] = useStore.getState().mailboxes;
    act(() => {
      setLang("fr");
      useStore.getState().applyMailboxUpdate({
        ...first,
        name: "Archives",
        semantic: { state: "failed", done: 10, total: 12000, failed: 0, reason: "not_enough_disk_space" },
      });
    });
    const section = openSettings();
    const preparation = within(section).getByTestId("model-preparation");
    expect(preparation).toHaveTextContent("Archives : la préparation s'est arrêtée à 10 sur 12 000 messages.");
  });

  it("hidden when the backend cannot tell the model status", async () => {
    vi.spyOn(mockApi, "getModelStatus").mockRejectedValue(new Error("unknown command get_model_status"));
    await renderApp();
    fireEvent.click(screen.getByTestId("settings-button"));
    expect(screen.queryByTestId("model-section")).toBeNull();
    expect(screen.getByTestId("mcp-section")).toBeInTheDocument();
  });
});

describe("Meaning toggle of the search bar (local model)", () => {
  it("with its tooltip; on, a French word finds English messages marked By meaning", async () => {
    await renderApp("installed");
    const toggle = screen.getByTestId("semantic-toggle");
    expect(toggle).toHaveAccessibleName("Meaning");
    expect(toggle).toHaveAttribute("title", "Also find messages about the same topic, in French or English");
    await act(async () => {
      await useStore.getState().runSearch("facture");
    });
    expect(screen.queryAllByTestId("message-row")).toHaveLength(0);
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    await waitFor(() => expect(screen.getAllByTestId("message-row").length).toBeGreaterThan(0));
    const badges = screen.getAllByTestId("semantic-match");
    expect(badges.length).toBe(screen.getAllByTestId("message-row").length);
    expect(badges[0]).toHaveTextContent("By meaning");
    expect(screen.getAllByTestId("message-row").some((r) => /invoice/i.test(r.textContent ?? ""))).toBe(true);
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    await waitFor(() => expect(screen.queryAllByTestId("message-row")).toHaveLength(0));
  });

  it("switches to relevance while on and brings back the previous sort, which stays the saved one", async () => {
    await renderApp("installed");
    act(() => useStore.getState().setSort("date_asc"));
    act(() => useStore.getState().setSemantic(true));
    expect(useStore.getState().sort).toBe("relevance");
    // another preference saved meanwhile keeps the sort of the user, not the forced relevance
    act(() => useStore.getState().toggleFacets());
    expect(JSON.parse(window.localStorage.getItem("mbox-viewer.prefs") ?? "{}")).toMatchObject({ sort: "date_asc" });
    act(() => useStore.getState().setSemantic(false));
    expect(useStore.getState().sort).toBe("date_asc");
    // a sort picked while Meaning is on is the choice of the user
    act(() => useStore.getState().setSemantic(true));
    act(() => useStore.getState().setSort("date_desc"));
    act(() => useStore.getState().setSemantic(false));
    expect(useStore.getState().sort).toBe("date_desc");
    expect(JSON.parse(window.localStorage.getItem("mbox-viewer.prefs") ?? "{}")).toMatchObject({ sort: "date_desc" });
  });
});
