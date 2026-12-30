import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import SavesList from "./SavesList";

vi.mock("../../services/keptSaveCopiesService", () => ({
  bytesKeptFromBeforeUpgrades: async (saveId: string) =>
    saveId === "save-with-copy" ? 24 * 1024 * 1024 : null,
}));

// Uses the real i18n instance rather than a mocked `t`, because two of these
// tests are about what i18next itself does with the value: resolving a
// backend-generated key, and escaping player text before it reaches
// `dangerouslySetInnerHTML`.
beforeAll(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

function save(overrides: Partial<{ id: string; name: string }> = {}) {
  return {
    id: "save-1",
    name: "Old Save",
    manager_name: "Jane Doe",
    team_name: "Alpha FC",
    db_filename: "save-1.db",
    checksum: "abc",
    created_at: "2026-08-01T00:00:00Z",
    last_played_at: "2026-08-02T00:00:00Z",
    ...overrides,
  };
}

function renderList(
  saves: ReturnType<typeof save>[],
  confirmDeleteId: string | null = null,
  options: { isLoading?: boolean; loadingSaveId?: string | null; unreadFiles?: string[] } = {},
) {
  render(
    <SavesList
      saves={saves}
      unreadFiles={options.unreadFiles}
      isLoading={options.isLoading ?? false}
      loadingSaveId={options.loadingSaveId}
      confirmDeleteId={confirmDeleteId}
      onLoad={vi.fn()}
      onDelete={vi.fn()}
      onConfirmDelete={vi.fn()}
      onClose={vi.fn()}
    />,
  );
}

describe("SavesList", () => {
  beforeEach(async () => {
    await i18n.changeLanguage("en");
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
    renderList([save({ id: "save-with-copy" })], "save-with-copy");

    expect(await screen.findByText(/are deleted too \(24 MB\)/)).toBeVisible();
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

    expect(screen.getByRole("status")).toHaveTextContent("Loading...");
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

    expect(screen.getByRole("status")).toBe(status);
    expect(status).toHaveTextContent("Loading...");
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
  it("does not delete from a confirmation left open while another save loads", () => {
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

    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(onDelete).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onConfirmDelete).toHaveBeenCalledWith(null);
  });
});
