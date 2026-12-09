import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App";
import { mockApi, resetMock } from "../api/mock";
import type { PeopleFilter, PeopleResponse, Person } from "../api";
import { setLang } from "../i18n";
import { resetStore, useStore } from "../store";

beforeEach(() => {
  setLang("en");
  resetMock();
  resetStore();
});

afterEach(() => {
  vi.restoreAllMocks();
});

function person(p: Partial<Person> & { address: string }): Person {
  return {
    name: null,
    names: [],
    domain: p.address.split("@")[1] ?? null,
    messages: 1,
    from_count: 1,
    to_count: 0,
    first_date: null,
    last_date: null,
    threads: 1,
    attachments: 0,
    ...p,
  };
}

async function renderApp() {
  render(<App />);
  await waitFor(() => expect(screen.getAllByTestId("message-row").length).toBeGreaterThan(0));
}

async function openPeople() {
  await renderApp();
  fireEvent.click(screen.getByTestId("sidebar-people"));
  return screen.findByTestId("people-view");
}

function rowOf(address: string): HTMLElement {
  const row = screen.getAllByTestId("people-row").find((r) => r.getAttribute("data-address") === address);
  if (!row) throw new Error(`row ${address} expected`);
  return row;
}

describe("people view", () => {
  it("person_without_name_shows_address_then_domain", async () => {
    vi.spyOn(mockApi, "getPeople").mockResolvedValue({
      total: 1,
      offset: 0,
      limit: 5000,
      people: [person({ address: "noreply@builds.example.org", domain: "builds.example.org", messages: 4 })],
      indexed_at: 0,
      computed_at: 0,
    });
    await openPeople();
    const row = await screen.findByTestId("people-row");
    expect(row.querySelector(".pp-line")).toHaveTextContent("noreply@builds.example.org");
    const sub = row.querySelector(".pp-sub");
    expect(sub).toHaveTextContent("builds.example.org");
    expect(sub).not.toHaveTextContent("noreply@");
  });

  it("opens from the sidebar, lists the mock people and sorts on a header click", async () => {
    const view = await openPeople();
    await waitFor(() => expect(within(view).getAllByTestId("people-row").length).toBeGreaterThan(3));
    const total = useStore.getState().people?.total ?? 0;
    expect(total).toBeGreaterThan(3);
    expect(screen.getByTestId("people-count")).toHaveTextContent(`${total} people`);
    // the sidebar shows the count once the directory is known
    expect(screen.getByTestId("sidebar-people")).toHaveTextContent(String(total));
    // default order: most messages first
    const counts = within(view)
      .getAllByTestId("people-row")
      .map((r) => Number(r.querySelector(".pp-messages")?.textContent));
    expect(counts).toEqual([...counts].sort((x, y) => y - x));

    const header = screen.getByTestId("people-header-name");
    expect(header).toHaveAttribute("aria-sort", "none");
    fireEvent.click(within(header).getByRole("button"));
    expect(header).toHaveAttribute("aria-sort", "ascending");
    expect(screen.getByTestId("people-header-messages")).toHaveAttribute("aria-sort", "none");
    const names = () => within(view).getAllByTestId("people-row").map((r) => r.querySelector(".pp-line")?.textContent ?? "");
    const asc = names();
    fireEvent.click(within(header).getByRole("button"));
    expect(header).toHaveAttribute("aria-sort", "descending");
    expect(names()[0]).not.toBe(asc[0]);

    // the filter narrows the list on the client and updates the count
    const getPeople = vi.spyOn(mockApi, "getPeople");
    fireEvent.change(screen.getByTestId("people-filter"), { target: { value: "bright" } });
    const rows = within(view).getAllByTestId("people-row");
    expect(rows.length).toBeGreaterThan(0);
    expect(rows.length).toBeLessThan(total);
    expect(rows.every((r) => r.textContent?.toLowerCase().includes("bright"))).toBe(true);
    expect(screen.getByTestId("people-count")).toHaveTextContent(`${rows.length} of ${total} people`);
    expect(getPeople).not.toHaveBeenCalled();
    fireEvent.change(screen.getByTestId("people-filter"), { target: { value: "zzzz-nobody" } });
    expect(screen.getByTestId("people-empty")).toHaveTextContent("No one matches the filter.");
  });

  it("card actions run the quoted query and close the view", async () => {
    await openPeople();
    await waitFor(() => expect(screen.getAllByTestId("people-row").length).toBeGreaterThan(0));
    expect(screen.queryByTestId("people-card")).toBeNull();
    // the full name and address are in the tooltip of the row (the cell may cut them)
    expect(rowOf("olivia.bennett@brightline.example")).toHaveAttribute("title", "Olivia Bennett <olivia.bennett@brightline.example>");
    fireEvent.click(rowOf("olivia.bennett@brightline.example"));
    expect(rowOf("olivia.bennett@brightline.example")).toHaveAttribute("aria-selected", "true");
    const card = screen.getByTestId("people-card");
    expect(card).toHaveTextContent("Olivia Bennett");
    expect(card).toHaveTextContent("olivia.bennett@brightline.example");
    await act(async () => {
      fireEvent.click(screen.getByTestId("people-action-from"));
    });
    const s = useStore.getState();
    expect(s.query).toBe('from:"olivia.bennett@brightline.example"');
    expect(s.history[0]).toBe('from:"olivia.bennett@brightline.example"');
    expect(s.peopleOpen).toBe(false);
    await waitFor(() => expect(screen.queryByTestId("people-view")).toBeNull());
    await waitFor(() => expect(useStore.getState().total).toBeGreaterThan(0));
  });

  it("copy address uses the clipboard with a toast, and Escape closes the view", async () => {
    // jsdom has no clipboard
    const copy = vi.spyOn(mockApi, "copyText").mockResolvedValue();
    await openPeople();
    await waitFor(() => expect(screen.getAllByTestId("people-row").length).toBeGreaterThan(0));
    fireEvent.click(rowOf("olivia.bennett@brightline.example"));
    await act(async () => {
      fireEvent.click(screen.getByTestId("people-action-copy"));
    });
    await waitFor(() => expect(useStore.getState().toasts.some((x) => x.title === "Address copied")).toBe(true));
    expect(copy).toHaveBeenCalledWith("olivia.bennett@brightline.example");
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByTestId("people-view")).toBeNull());
    expect(screen.getAllByTestId("message-row").length).toBeGreaterThan(0);
  });

  it("a search typed in the search bar closes the view", async () => {
    await openPeople();
    const input = screen.getByTestId("search-input");
    fireEvent.change(input, { target: { value: "atlas" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(screen.queryByTestId("people-view")).toBeNull());
    expect(useStore.getState().peopleOpen).toBe(false);
    await waitFor(() => expect(useStore.getState().activeQuery).toBe("atlas"));
  });

  it("loadPeople pages until total is reached", async () => {
    const all = Array.from({ length: 7000 }, (_, i) => person({ address: `p${String(i).padStart(4, "0")}@x.org` }));
    const calls: PeopleFilter[] = [];
    vi.spyOn(mockApi, "getPeople").mockImplementation(async (_id, filter): Promise<PeopleResponse> => {
      calls.push(filter);
      const offset = filter.offset ?? 0;
      const limit = filter.limit ?? 50;
      return { total: all.length, offset, limit, people: all.slice(offset, offset + limit), indexed_at: 0, computed_at: 0 };
    });
    await act(async () => {
      await useStore.getState().init();
    });
    const id = useStore.getState().activeMailboxId ?? "";
    await act(async () => {
      await useStore.getState().loadPeople(id);
    });
    const people = useStore.getState().people;
    expect(people?.status).toBe("ready");
    expect(people?.items).toHaveLength(7000);
    expect(people?.total).toBe(7000);
    expect(useStore.getState().peopleCounts[id]).toBe(7000);
    expect(calls).toEqual([
      { sort: "messages", order: "desc", offset: 0, limit: 5000 },
      { sort: "messages", order: "desc", offset: 5000, limit: 5000 },
    ]);
  });

  it("a failure after the first page keeps the rows and shows the error with Retry", async () => {
    const all = Array.from({ length: 7000 }, (_, i) => person({ address: `p${String(i).padStart(4, "0")}@x.org` }));
    const getPeople = vi.spyOn(mockApi, "getPeople").mockImplementation(async (_id, filter): Promise<PeopleResponse> => {
      const offset = filter.offset ?? 0;
      if (offset > 0) throw { kind: "io", message: "disk read failed", code: "other", params: {} };
      return { total: all.length, offset, limit: 5000, people: all.slice(0, 5000), indexed_at: 0, computed_at: 0 };
    });
    await openPeople();
    const alert = await screen.findByTestId("people-error");
    expect(alert).toHaveTextContent("disk read failed");
    expect(useStore.getState().people?.status).toBe("error");
    expect(useStore.getState().people?.items).toHaveLength(5000);
    expect(screen.getAllByTestId("people-row").length).toBeGreaterThan(0);
    // Retry loads the directory again
    getPeople.mockClear();
    fireEvent.click(within(alert).getByRole("button"));
    await waitFor(() => expect(getPeople).toHaveBeenCalledWith(expect.any(String), expect.objectContaining({ offset: 0 })));
  });

  it("a reindex while the view is closed drops the directory: reopening loads it again", async () => {
    await openPeople();
    await waitFor(() => expect(screen.getAllByTestId("people-row").length).toBeGreaterThan(0));
    const id = useStore.getState().activeMailboxId ?? "";
    expect(useStore.getState().peopleCounts[id]).toBeGreaterThan(0);
    fireEvent.click(screen.getByTestId("people-back"));
    expect(screen.queryByTestId("people-view")).toBeNull();
    const getPeople = vi.spyOn(mockApi, "getPeople");
    // the simulated reindex runs on timers (about 3 s)
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      await act(async () => {
        await useStore.getState().reindexMailbox(id);
      });
      await act(async () => {
        vi.advanceTimersByTime(5000);
      });
    } finally {
      vi.useRealTimers();
    }
    expect(useStore.getState().people).toBeNull();
    expect(useStore.getState().peopleCounts[id]).toBeUndefined();
    expect(screen.getByTestId("sidebar-people")).toHaveTextContent(/^People$/);
    expect(getPeople).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTestId("sidebar-people"));
    await waitFor(() => expect(getPeople).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.getAllByTestId("people-row").length).toBeGreaterThan(0));
  });

  it("shows the progress line while the directory is computed", async () => {
    let finish: (r: PeopleResponse) => void = () => {};
    vi.spyOn(mockApi, "getPeople").mockImplementation(
      () =>
        new Promise<PeopleResponse>((resolve) => {
          finish = resolve;
        }),
    );
    await openPeople();
    const loading = await screen.findByTestId("people-loading");
    const id = useStore.getState().activeMailboxId ?? "";
    act(() => {
      useStore.setState((s) => ({ people: s.people ? { ...s.people, progress: { mailbox_id: id, done: 1000, total: 4000 } } : null }));
    });
    expect(loading).toHaveTextContent("Reading 1,000 of 4,000 messages");
    await act(async () => {
      finish({ total: 0, offset: 0, limit: 5000, people: [], indexed_at: 0, computed_at: 0 });
    });
    expect(screen.queryByTestId("people-loading")).toBeNull();
    expect(screen.getByTestId("people-empty")).toHaveTextContent("No one yet");
  });
});
