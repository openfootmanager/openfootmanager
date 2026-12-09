import { render, screen } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import SavesList from "./SavesList";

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
  options: { isLoading?: boolean; loadingSaveId?: string | null } = {},
) {
  render(
    <SavesList
      saves={saves}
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
   * Given a save that reports its in-game date and how many days have passed
   * When the Load Game list renders it
   * Then the in-game date and the day count are shown, distinct from the wall-clock last-played stamp.
   */
  it("shows a save's in-game date and days elapsed", () => {
    renderList([save({ game_date: "2026-08-15T00:00:00Z", days_elapsed: 45 })]);

    // en renders as en-GB (day-month-year), so the date reads "15 August 2026".
    // days_elapsed is 0-based, so 45 days elapsed is the 46th day of the career.
    expect(screen.getByText("15 August 2026")).toBeInTheDocument();
    expect(screen.getByText("Day 46")).toBeInTheDocument();
  });

  /**
   * Given a save whose database could not be read, so it has no in-game date
   * When the Load Game list renders it
   * Then the in-game time row is hidden rather than showing a blank or a zero.
   */
  it("hides the in-game time row when a save has no game date", () => {
    renderList([save({ game_date: null, days_elapsed: null })]);

    // Any day label is absent, so a regression that rendered the row with a
    // zero fallback ("Day 1") would fail here rather than slip past "Day 45".
    expect(screen.queryByText(/Day \d/)).not.toBeInTheDocument();
    expect(screen.queryByText(/15 August 2026/)).not.toBeInTheDocument();
  });
});
