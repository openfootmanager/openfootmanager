import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createRef, type Ref } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import type { ShowMissedDays } from "../MissedDaysBar";
import SavesList from "./SavesList";

const bytesKept = vi.hoisted(() => vi.fn());
vi.mock("../../services/keptSaveCopiesService", () => ({
  bytesKeptFromBeforeUpgrades: bytesKept,
}));

// Uses the real i18n instance rather than a mocked `t`, because two of these
// tests are about what i18next itself does with the value: resolving a
// backend-generated key, and escaping player text before it reaches
// `dangerouslySetInnerHTML`.
beforeAll(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

function save(
  overrides: Partial<{
    id: string;
    name: string;
    game_date: string | null;
    days_elapsed: number | null;
  }> = {},
) {
  return {
    id: "save-1",
    name: "Old Save",
    manager_name: "Jane Doe",
    team_name: "Alpha FC",
    db_filename: "save-1.db",
    checksum: "abc",
    created_at: "2026-08-01T00:00:00Z",
    last_played_at: "2026-08-02T00:00:00Z",
    game_date: "2026-08-15T00:00:00Z",
    days_elapsed: 45,
    ...overrides,
  };
}

function renderList(
  saves: ReturnType<typeof save>[],
  confirmDeleteId: string | null = null,
  options: {
    isLoading?: boolean;
    loadingSaveId?: string | null;
    unreadFiles?: string[];
    uncomparedFiles?: string[];
    onDelete?: (saveId: string) => void;
    showMissedDays?: Ref<ShowMissedDays>;
  } = {},
) {
  render(
    <SavesList
      saves={saves}
      unreadFiles={options.unreadFiles}
      uncomparedFiles={options.uncomparedFiles}
      isLoading={options.isLoading ?? false}
      loadingSaveId={options.loadingSaveId}
      showMissedDays={options.showMissedDays}
      confirmDeleteId={confirmDeleteId}
      onLoad={vi.fn()}
      onDelete={options.onDelete ?? vi.fn()}
      onConfirmDelete={vi.fn()}
      onClose={vi.fn()}
    />,
  );
}

describe("SavesList", () => {
  beforeEach(async () => {
    bytesKept.mockReset().mockResolvedValue(null);
    await i18n.changeLanguage("en");
  });

  /** Given both kinds of failure, when listing, then each file has the right notice. */
  it("distinguishes an unfinished comparison from a failed read", () => {
    renderList([save()], null, { unreadFiles: ["busy.db"], uncomparedFiles: ["copy.db"] });

    const failed = screen.getByText(/couldn't be read/);
    expect(failed).toHaveTextContent("busy.db");
    expect(failed).not.toHaveTextContent("copy.db");
    expect(screen.getByText(/1 save file couldn't be fully checked/)).toHaveTextContent("copy.db");
  });

  /** Given several copies, when listing, then the plural notice names every copy. */
  it("names all the copies that could not be compared", () => {
    renderList([save()], null, { uncomparedFiles: ["a.db", "b.db"] });

    expect(screen.getByText(/2 save files couldn't be fully checked/)).toHaveTextContent(
      "a.db, b.db",
    );
    expect(screen.queryByText(/couldn't be read/)).toBeNull();
  });

  /** Given two copies in Czech, when listing, then the notice uses the few form. */
  it("uses the Czech few form for two copies", async () => {
    await i18n.changeLanguage("cs");
    renderList([save()], null, { uncomparedFiles: ["a.db", "b.db"] });

    expect(screen.getByText(/2 soubory uložených her/)).toHaveTextContent("a.db, b.db");
  });

  /**
   * Given a listing that read two careers and could not read a third file just now
   * When the list is shown
   * Then the careers are listed and the unread file is named beside them (#1640)
   */
  it("names the save files it could not read beside the careers it lists", () => {
    renderList([save()], null, { unreadFiles: ["charlie.db"] });

    expect(screen.getByText("Old Save")).toBeInTheDocument();
    expect(screen.getByText(/couldn't be read/)).toHaveTextContent("charlie.db");
  });

  /**
   * Given a listing that could read none of the save files
   * When the list is shown
   * Then the files are named, and the list does not say there are no saves (#1640)
   */
  /**
   * Given a listing that could not read files with long names
   * When the notice is shown
   * Then the instruction comes before the names, so a long list can never push it out of view,
   *      and the text may break anywhere rather than overflow the box (#1640)
   */
  it("puts the instruction before the unread file names, which may wrap", () => {
    renderList([], null, { unreadFiles: ["a".repeat(80) + ".db"] });

    const notice = screen.getByText(/couldn't be read/);
    const text = notice.textContent ?? "";
    expect(text.indexOf("open this list again")).toBeLessThan(text.indexOf("aaaa"));
    expect(notice).toHaveClass("min-w-0", "wrap-anywhere");
  });

  it("names the unread files instead of saying there are no saves", () => {
    renderList([], null, { unreadFiles: ["alpha.db", "bravo.db"] });

    expect(screen.getByText(/couldn't be read/)).toHaveTextContent("alpha.db, bravo.db");
    expect(screen.queryByText(i18n.t("menu.noSaves"))).toBeNull();
  });

  it("resolves a save name the game generated as a translation key", () => {
    renderList([save({ name: "be.save.defaultName?manager=Jane%20Doe" })]);

    expect(screen.getByText("Jane Doe's Career")).toBeInTheDocument();
  });

  it("translates that name into the player's language", async () => {
    await i18n.changeLanguage("fr");
    renderList([save({ name: "be.save.defaultName?manager=Jane%20Doe" })]);

    expect(screen.getByText("Carrière de Jane Doe")).toBeInTheDocument();
  });

  // Saves written before the key existed, and any the player renamed, are
  // plain text and must survive untouched.
  it("shows a plain save name unchanged", () => {
    renderList([save({ name: "My 1997 run" })]);

    expect(screen.getByText("My 1997 run")).toBeInTheDocument();
  });

  /**
   * Given a long save name carrying a second career's time to the second
   * When the list renders it
   * Then the name wraps instead of truncating the suffix that tells copies apart
   */
  it("lets a long saved name wrap rather than truncating its timestamp", () => {
    const name = "Treble (stable, 1 March 2099 at 12:00:01)";
    renderList([save({ name })]);

    expect(screen.getByText(name)).toHaveClass("break-words");
    expect(screen.getByText(name)).not.toHaveClass("truncate");
  });

  /**
   * Given a career with a copy kept from before it was upgraded
   * When the player is asked to confirm its delete
   * Then the question says that the copy goes too (#1704).
   */
  it("says that a career's kept copies are deleted with it", async () => {
    bytesKept.mockResolvedValue(24 * 1024 * 1024);
    renderList([save()], "save-1");

    expect(await screen.findByText(/are deleted too \(24 MB\)/)).toBeVisible();
    expect(bytesKept).toHaveBeenCalledWith("save-1");
  });

  /**
   * Given a career whose kept copies take a while to look up, as they do while another one loads
   * When the player presses Delete before the answer is there, and again after it
   * Then only the second press deletes: the first was made without knowing that the copies go too.
   */
  it("waits to know about kept copies before it lets a career be deleted", async () => {
    let answer: (bytes: number) => void = () => {};
    bytesKept.mockReturnValue(
      new Promise<number>((resolve) => {
        answer = resolve;
      }),
    );
    const onDelete = vi.fn();
    renderList([save()], "save-1", { onDelete });
    const button = screen.getByRole("button", { name: "Delete" });

    expect(button).toBeDisabled();
    fireEvent.click(button);
    expect(onDelete).not.toHaveBeenCalled();

    await act(async () => answer(24 * 1024 * 1024));
    expect(screen.getByText(/are deleted too \(24 MB\)/)).toBeVisible();
    fireEvent.click(button);
    expect(onDelete).toHaveBeenCalledWith("save-1");
  });

  /**
   * Given a career whose kept copies cannot be looked up
   * When the player is asked to confirm its delete
   * Then the question says that any copies go too, and the career can be deleted.
   */
  it("lets a career be deleted when its kept copies are not known, and says so", async () => {
    bytesKept.mockRejectedValue("be.error.saveIndex.loadFailed");
    const onDelete = vi.fn();
    renderList([save()], "save-1", { onDelete });

    expect(
      await screen.findByText("Any copies of it from before an update are deleted too."),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(onDelete).toHaveBeenCalledWith("save-1");
  });

  /**
   * Given a career with no copy
   * When the player is asked to confirm its delete
   * Then nothing is said of copies, and the career can be deleted.
   */
  it("says nothing of copies for a career without one", async () => {
    renderList([save()], "save-1");

    await waitFor(() => expect(screen.getByRole("button", { name: "Delete" })).toBeEnabled());
    expect(screen.queryByText(/before an update/)).toBeNull();
  });

  // `menu.deleteConfirm` carries its own <strong> markup, so it is rendered
  // through dangerouslySetInnerHTML. The save name inside it is player text.
  it("escapes markup in a save name instead of rendering it", () => {
    const { container } = render(
      <SavesList
        saves={[save({ name: '<img src=x onerror="alert(1)">' })]}
        isLoading={false}
        confirmDeleteId="save-1"
        onLoad={vi.fn()}
        onDelete={vi.fn()}
        onConfirmDelete={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(container.querySelector("img")).toBeNull();
    // The <strong> the translation itself provides must still be real markup.
    expect(container.querySelector("strong")).not.toBeNull();
    expect(container.textContent).toContain('<img src=x onerror="alert(1)">');
  });

  /**
   * Given the Load Game list, whose close control is an icon alone
   * When it is looked up by what a screen reader announces
   * Then it is named "Close" and shows a focus ring.
   */
  it("names its close control and gives it a focus ring", () => {
    renderList([save()]);

    const close = screen.getByRole("button", { name: "Close" });
    expect(close).toHaveClass("focus-visible:ring-focus");
  });

  /**
   * Given the list is fetching saves
   * When it renders
   * Then its own status stays empty: MainMenu's persistent region owns the list announcement,
   *      so the first populated status is not mounted inside the list.
   */
  it("leaves the list-loading announcement to the parent", () => {
    renderList([], null, { isLoading: true });

    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  /** Given one save is being loaded, when the list renders, then it says that it is loading. */
  it("announces the save it is loading", () => {
    renderList([save()], null, { loadingSaveId: "save-1" });

    // The first is the list's; the row being loaded has one for its missed matches.
    expect(screen.getAllByRole("status")[0]).toHaveTextContent("Loading...");
  });

  /**
   * Given the list is already shown and no save is loading
   * When one save starts loading
   * Then the status region that was mounted before says so: its text changed, rather than a new
   *      region appearing, which screen readers can miss.
   */
  it("announces a save loading through the region that was already mounted", () => {
    const props = {
      saves: [save()],
      isLoading: false,
      confirmDeleteId: null,
      onLoad: vi.fn(),
      onDelete: vi.fn(),
      onConfirmDelete: vi.fn(),
      onClose: vi.fn(),
    };
    const { rerender } = render(<SavesList {...props} loadingSaveId={null} />);
    const status = screen.getByRole("status");
    expect(status).toBeEmptyDOMElement();

    rerender(<SavesList {...props} loadingSaveId="save-1" />);

    expect(screen.getAllByRole("status")[0]).toBe(status);
    expect(status).toHaveTextContent("Loading...");
  });

  /**
   * Given a save whose career started on 1 July and has reached 15 August
   * When the Load Game list renders it in English
   * Then it shows that day, day first, and the 45 days that have passed
   */
  it("shows a save's in-game date and days elapsed", () => {
    renderList([save({ game_date: "2026-08-15T00:00:00Z", days_elapsed: 45 })]);

    expect(screen.getByText("15 August 2026")).toBeInTheDocument();
    expect(screen.getByText("Day 45")).toBeInTheDocument();
  });

  /**
   * Given a career saved on its opening day, so no day has passed
   * When the Load Game list renders it
   * Then it says so, and does not hide the row for a zero
   */
  it("shows a career on its opening day as day 0", () => {
    renderList([save({ game_date: "2026-07-01T00:00:00+00:00", days_elapsed: 0 })]);

    expect(screen.getByText("1 July 2026")).toBeInTheDocument();
    expect(screen.getByText("Day 0")).toBeInTheDocument();
  });

  /**
   * Given a career on its opening day, and a language whose short form for a day is an ordinal
   * When the Load Game list renders it in that language
   * Then it counts the days that have passed: there is no "zeroth day" of a career
   */
  it.each([
    ["cs", "Uplynulo dní: 0"],
    ["tr", "0 gün geçti"],
    ["id", "0 hari berlalu"],
    ["zh-CN", "已过0天"],
  ])("counts the days that have passed in %s", async (language, text) => {
    await i18n.changeLanguage(language);

    renderList([save({ game_date: "2026-07-01T00:00:00+00:00", days_elapsed: 0 })]);

    expect(screen.getByText(text)).toBeInTheDocument();
  });

  /**
   * Given a save whose database could not be read, so it has no in-game date
   * When the Load Game list renders it
   * Then the in-game time row is hidden rather than showing a blank or a zero.
   */
  it("hides the in-game time row when a save has no game date", () => {
    renderList([save({ game_date: null, days_elapsed: null })]);

    // Any day label: a row that fell back to zero would read "Day 0".
    expect(screen.queryByText(/Day \d/)).not.toBeInTheDocument();
    expect(screen.queryByText(/15 August 2026/)).not.toBeInTheDocument();
  });

  /**
   * Given three saves, the second of them loading
   * When it is told that 12 of the 48 days it missed are played
   * Then the one progress bar is on its row, after its name and before the next save's
   */
  it("shows the missed matches on the row of the save that is loading", () => {
    const showMissedDays = createRef<ShowMissedDays>();
    const names = ["First Save", "Second Save", "Third Save"];
    renderList(
      names.map((name) => save({ id: name, name })),
      null,
      { loadingSaveId: "Second Save", showMissedDays },
    );

    act(() => showMissedDays.current?.({ days_played: 12, days: 48 }));

    const bar = screen.getByRole("progressbar", { name: "Playing the matches this save missed" });
    const follows = (first: Node, second: Node) =>
      Boolean(first.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING);
    expect(follows(screen.getByText("Second Save"), bar)).toBe(true);
    expect(follows(bar, screen.getByText("Third Save"))).toBe(true);
  });

  /**
   * Given a save being loaded, with an empty status region on its row
   * When it is told of the first of the days it missed, and then of the next
   * Then that same region says that its missed matches are being played, and says no more for the
   *      second day
   */
  it("announces once that the missed matches are being played", () => {
    const showMissedDays = createRef<ShowMissedDays>();
    renderList([save()], null, { loadingSaveId: "save-1", showMissedDays });
    const [, region] = screen.getAllByRole("status");
    expect(region).toBeEmptyDOMElement();

    act(() => showMissedDays.current?.({ days_played: 1, days: 48 }));
    expect(region).toHaveTextContent(/^Playing the matches this save missed$/);

    act(() => showMissedDays.current?.({ days_played: 2, days: 48 }));
    expect(region).toHaveTextContent(/^Playing the matches this save missed$/);
  });

  /**
   * Given a save being loaded, whose button has the focus
   * When it is told of the first of the days it missed, and then of the next
   * Then its progress bar is brought into view once, as it appears, and the button keeps the focus
   */
  it("brings the missed matches into view once and leaves the focus on the save", () => {
    const broughtIntoView: { element: Element; how: unknown }[] = [];
    const original = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (this: Element, how?: unknown) {
      broughtIntoView.push({ element: this, how });
    };
    try {
      const showMissedDays = createRef<ShowMissedDays>();
      renderList([save()], null, { loadingSaveId: "save-1", showMissedDays });
      const button = screen.getByRole("button", { name: /Old Save/ });
      button.focus();
      expect(broughtIntoView).toHaveLength(0);

      act(() => showMissedDays.current?.({ days_played: 1, days: 48 }));
      act(() => showMissedDays.current?.({ days_played: 2, days: 48 }));

      const bar = screen.getByRole("progressbar", {
        name: "Playing the matches this save missed",
      });
      expect(broughtIntoView).toHaveLength(1);
      expect(broughtIntoView[0].element).toContainElement(bar);
      expect(broughtIntoView[0].how).toEqual({ block: "nearest" });
      expect(button).toHaveFocus();
    } finally {
      Element.prototype.scrollIntoView = original;
    }
  });

  /**
   * Given an old save, whose first load converts it and can take ten seconds
   * When it is being loaded
   * Then its row says so in words, and the other saves' rows do not.
   */
  it("says on the row that the save is loading", () => {
    renderList([save(), save({ id: "save-2", name: "Other Save" })], null, {
      loadingSaveId: "save-1",
    });

    const row = (name: RegExp) => screen.getByRole("button", { name });
    expect(within(row(/Old Save/)).getByText("Loading...")).toBeInTheDocument();
    expect(within(row(/Other Save/)).queryByText("Loading...")).not.toBeInTheDocument();
  });

  /**
   * Given a save being loaded
   * When the player clicks it again, another save, or a delete button
   * Then nothing is loaded and nothing is asked: a second load would wait its turn and replace the
   *      career just opened, and a delete would remove it.
   */
  it("takes no other request while a save is loading", () => {
    const onLoad = vi.fn();
    const onConfirmDelete = vi.fn();
    render(
      <SavesList
        saves={[save(), save({ id: "save-2", name: "Other Save" })]}
        isLoading={false}
        loadingSaveId="save-1"
        confirmDeleteId={null}
        onLoad={onLoad}
        onDelete={vi.fn()}
        onConfirmDelete={onConfirmDelete}
        onClose={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /Old Save/ }));
    fireEvent.click(screen.getByRole("button", { name: /Other Save/ }));
    for (const button of screen.getAllByRole("button", { name: "Delete save" })) {
      fireEvent.click(button);
    }

    expect(onLoad).not.toHaveBeenCalled();
    expect(onConfirmDelete).not.toHaveBeenCalled();
  });

  /**
   * Given the player was asked to confirm deleting one save, and then started loading another
   * When they press Delete in the confirmation still on screen
   * Then nothing is deleted: the delete would wait for the load to end and then remove the save.
   *      Cancel still answers.
   */
  it("does not delete from a confirmation left open while another save loads", async () => {
    const onDelete = vi.fn();
    const onConfirmDelete = vi.fn();
    render(
      <SavesList
        saves={[save(), save({ id: "save-2", name: "Other Save" })]}
        isLoading={false}
        loadingSaveId="save-2"
        confirmDeleteId="save-1"
        onLoad={vi.fn()}
        onDelete={onDelete}
        onConfirmDelete={onConfirmDelete}
        onClose={vi.fn()}
      />,
    );

    // Once its kept copies are known, so that only the load is in the way.
    await act(async () => {});
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(onDelete).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onConfirmDelete).toHaveBeenCalledWith(null);
  });
});
