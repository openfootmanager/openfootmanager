import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { installScrollGeometry } from "../../../test-utils/scrollGeometry";

import { useSettingsStore } from "../../../store/settingsStore";
import { PlayersTab } from "./PlayersTab";
import { emptyPlayer, emptyTeam } from "./helpers";
import type { PlayerDef, Position, TeamDef } from "./types";

// jsdom lays nothing out: the fixture gives the scroller a viewport and puts the list below a toolbar,
// moving the list's top with the scroll as a browser does, so a scroll test can fail.
const LIST_OFFSET = 120;
let restoreGeometry: () => void;
beforeEach(() => {
  restoreGeometry = installScrollGeometry({ viewportHeight: 640, listOffset: LIST_OFFSET });
});
afterEach(() => restoreGeometry());

const useAssetDataUrl = vi.fn(() => null);

vi.mock("../../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../../../hooks/useAssetDataUrl", () => ({
  useAssetDataUrl: (...args: unknown[]) => useAssetDataUrl(...(args as [])),
  evictAssetDataUrl: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    // Echo the key back, interpolating counts so a test can assert on the
    // numbers without depending on the English wording.
    t: (key: string, opts?: string | Record<string, string | number>) => {
      if (opts && typeof opts === "object") {
        const parts = Object.entries(opts)
          .filter(([name]) => name !== "defaultValue")
          .map(([name, value]) => `${name}=${value}`);
        return parts.length > 0 ? `${key} ${parts.join(" ")}` : key;
      }
      return typeof opts === "string" ? opts : key;
    },
    i18n: { language: "en" },
  }),
}));

function players(
  count: number,
  overrides: (i: number) => Partial<PlayerDef> = () => ({}),
): PlayerDef[] {
  return Array.from({ length: count }, (_, i) => ({
    ...emptyPlayer(),
    id: `p${i}`,
    name: `Player ${i}`,
    ...overrides(i),
  }));
}

function renderTab(props: Partial<React.ComponentProps<typeof PlayersTab>> = {}) {
  const onEdit = vi.fn();
  render(
    <div data-testid="scroller" data-scroll-container="">
      <PlayersTab
        players={players(500)}
        onAdd={() => {}}
        onEdit={onEdit}
        onDelete={() => {}}
        {...props}
      />
    </div>,
  );
  return { onEdit };
}

// The list is a window: a row far down is rendered only once the scroller has been moved to it
// (jsdom has no layout, so every row is taken to be 36 px: rows touch, with no gap).
const ROW_STEP = 36;

async function scrollToPlayer(row: number) {
  const scroller = screen.getByTestId("scroller");
  scroller.scrollTop = LIST_OFFSET + row * ROW_STEP;
  fireEvent.scroll(scroller);
  await waitFor(() => expect(screen.getByText(`Player ${row}`)).toBeInTheDocument());
}

/** The edit button of the row that shows `text`. */
function editButtonOf(text: string): HTMLElement {
  const row = screen.getByText(text).closest('[role="listitem"]') as HTMLElement;
  return within(row).getByTitle("worldEditor.editPlayer");
}

function editButtons() {
  // Each row's edit button is named by its `title`. Counting them by title matches the attribute
  // directly; a role query with `name` computes the accessible name of every button in the list
  // (the first such query on a fresh DOM took over a second), which is what made this file time
  // out under load.
  return screen.queryAllByTitle("worldEditor.editPlayer");
}

/** Renders 500 players and hands back a way to move the selection, as opening a record does. */
function renderTabForRerender() {
  const props = {
    players: players(500),
    onAdd: () => {},
    onEdit: vi.fn(),
    onDelete: () => {},
  };
  const view = render(
    <div data-testid="scroller" data-scroll-container="">
      <PlayersTab {...props} selectedIndex={null} />
    </div>,
  );
  return {
    select: (selectedIndex: number) =>
      view.rerender(
        <div data-testid="scroller" data-scroll-container="">
          <PlayersTab {...props} selectedIndex={selectedIndex} />
        </div>,
      ),
  };
}

describe("PlayersTab", () => {
  /**
   * Given players whose ids are all blank (a package that needs repairing) and a keyboard user on one
   *   of them, scrolled away
   * When a row above it is removed, as an undo does, and the list re-renders with the same records
   * Then focus stays on the same record and its node: the editor's own row key follows the record,
   *   not its index, so the removal cannot hand focus to a neighbour or unmount the focused row
   */
  it("keeps keyboard focus on a blank-id player when a row above it is removed", async () => {
    const all = players(300, () => ({ id: "" }));
    const tabOf = (rows: PlayerDef[]) => (
      <div data-testid="scroller" data-scroll-container="">
        <PlayersTab players={rows} onAdd={() => {}} onEdit={() => {}} onDelete={() => {}} />
      </div>
    );
    const view = render(tabOf(all));
    await scrollToPlayer(101);
    const focused = screen.getByText("Player 101").closest('[role="listitem"]') as HTMLElement;
    focused.focus();
    await scrollToPlayer(250);
    expect(document.activeElement).toBe(focused);

    view.rerender(tabOf(all.slice(1)));

    expect(document.activeElement).toBe(focused);
    expect(focused.textContent).toContain("Player 101");
    expect(focused.getAttribute("aria-posinset")).toBe("101");
  });

  it("renders a window of rows rather than every player", () => {
    // A package with a full pyramid holds tens of thousands of players, and every row on the page
    // is what made the list slow: 17,098 of them were 394,000 elements and a 5 GB web view.
    renderTab();

    expect(editButtons().length).toBeGreaterThan(5);
    expect(editButtons().length).toBeLessThan(40);
  });

  it("says how many players the list holds", () => {
    renderTab();

    expect(screen.getByText("common.nResults count=500")).toBeInTheDocument();
  });

  it("names the list and gives each row its place in the whole of it", () => {
    renderTab();

    const rows = screen.getAllByRole("listitem");
    expect(screen.getByRole("list", { name: "worldEditor.sectionPlayers" })).toBeInTheDocument();
    expect(rows[0]).toHaveAttribute("aria-setsize", "500");
    expect(rows[0]).toHaveAttribute("aria-posinset", "1");
  });

  it("offers no Load more: the rest of the list is a scroll away", () => {
    renderTab();

    expect(screen.queryByText("common.loadMore")).not.toBeInTheDocument();
  });

  it("addresses a row it scrolled to by its index in the whole list", async () => {
    // Edit, delete and duplicate all take the unfiltered index: a row that was only rendered once
    // the list scrolled to it must carry its real one.
    const { onEdit } = renderTab();

    await scrollToPlayer(300);
    fireEvent.click(editButtonOf("Player 300"));

    expect(onEdit).toHaveBeenCalledWith(300);
  });

  it("addresses a searched row by its index in the whole list", () => {
    const { onEdit } = renderTab({ players: players(500) });

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchPlayers" }), {
      target: { value: "Player 123" },
    });
    fireEvent.click(editButtons()[0]);

    expect(onEdit).toHaveBeenCalledWith(123);
  });

  it("goes back to the top of the list when the search changes", async () => {
    renderTab();
    await scrollToPlayer(300);

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchPlayers" }), {
      target: { value: "Player" },
    });

    await waitFor(() => expect(screen.getByText("Player 0")).toBeInTheDocument());
    expect(screen.getByTestId("scroller").scrollTop).toBe(LIST_OFFSET);
  });

  it("says so when a search matches nothing, instead of going blank", () => {
    renderTab();

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchPlayers" }), {
      target: { value: "nobody by that name" },
    });

    expect(editButtons()).toHaveLength(0);
    expect(screen.getByText("common.noResults")).toBeInTheDocument();
  });

  it("finds a player by the club name shown in the row", () => {
    const teams: TeamDef[] = [{ ...emptyTeam(), id: "nsfc", name: "Northshire FC" }];
    const { onEdit } = renderTab({
      players: players(3, (i) => (i === 1 ? { club: "nsfc" } : {})),
      teams,
    });

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchPlayers" }), {
      target: { value: "northshire" },
    });
    fireEvent.click(editButtons()[0]);

    expect(onEdit).toHaveBeenCalledWith(1);
  });

  it("reads only the photos of the rows in the window on mount", () => {
    useAssetDataUrl.mockClear();
    renderTab({ players: players(500, (i) => ({ photo: `photos/${i}.png` })), projectDir: "/pkg" });

    // Distinct photos, not calls: a row may render again once the window has been measured.
    const asked = new Set((useAssetDataUrl.mock.calls as unknown[][]).map(([photo]) => photo));
    expect(asked.size).toBeGreaterThan(0);
    expect(asked.size).toBeLessThanOrEqual(40);
  });

  it("keeps the youth and senior lists apart", () => {
    renderTab({
      players: players(4, (i) => ({ youth: i < 3 })),
      youthOnly: true,
    });

    expect(editButtons()).toHaveLength(3);
    expect(screen.getByText("common.nResults count=3")).toBeInTheDocument();
  });

  it("scrolls the selected row into view when the selection moves to a row out of the window", async () => {
    // Opening a record, or duplicating one (which selects the copy just below it), must show the row.
    const { select } = renderTabForRerender();

    select(450);

    await waitFor(() => expect(screen.getByText("Player 450")).toBeInTheDocument());
  });

  it("keeps showing the selected row as the selection walks down the list", async () => {
    const { select } = renderTabForRerender();

    select(99);
    await waitFor(() => expect(screen.getByText("Player 99")).toBeInTheDocument());
    select(100);
    await waitFor(() => expect(screen.getByText("Player 100")).toBeInTheDocument());
  });
});

describe("PlayersTab position column", () => {
  it("shows the position of each rendered player", () => {
    renderTab({ players: players(2, () => ({ position: "Striker" as Position })) });

    expect(screen.getAllByText(/common\.positions\.Striker/)).toHaveLength(2);
  });
});

describe("PlayersTab position filter", () => {
  /** The shared filters' position chip for a line, or the detailed position in its panel. */
  const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
  const defenders = () => press("common.positionGroups.Defender");

  const mixedSquad = () => [
    { ...emptyPlayer(), id: "gk", name: "Ana", position: "Goalkeeper" as Position },
    { ...emptyPlayer(), id: "cb", name: "Bo", position: "CenterBack" as Position },
    { ...emptyPlayer(), id: "lb", name: "Cyd", position: "LeftBack" as Position },
    { ...emptyPlayer(), id: "st", name: "Dee", position: "Striker" as Position },
  ];

  it("narrows the list to the goalkeepers", () => {
    // The reported use: how many goalkeepers does this package have?
    renderTab({ players: mixedSquad() });

    press("common.positionGroups.Goalkeeper");

    expect(editButtons()).toHaveLength(1);
    expect(screen.getByText("common.nResults count=1")).toBeInTheDocument();
  });

  it("narrows the list to a whole group", () => {
    renderTab({ players: mixedSquad() });

    defenders();

    expect(editButtons()).toHaveLength(2);
  });

  it("narrows a chosen group to exact positions", () => {
    renderTab({ players: mixedSquad() });

    defenders();
    press("common.positions.CenterBack");

    expect(editButtons()).toHaveLength(1);
    expect(screen.getByText("Cyd")).toBeInTheDocument();
  });

  it("still addresses a filtered row by its index in the whole list", () => {
    const { onEdit } = renderTab({ players: mixedSquad() });

    press("common.positionGroups.Forward");
    fireEvent.click(editButtons()[0]);

    expect(onEdit).toHaveBeenCalledWith(3);
  });

  it("applies the position and the search together", () => {
    renderTab({ players: mixedSquad() });

    defenders();
    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchPlayers" }), {
      target: { value: "cyd" },
    });

    expect(editButtons()).toHaveLength(1);
  });

  it("goes back to the top of the list when the position changes", async () => {
    renderTab({ players: players(500, () => ({ position: "Striker" as Position })) });
    await scrollToPlayer(300);

    press("common.positionGroups.Forward");

    await waitFor(() => expect(screen.getByText("Player 0")).toBeInTheDocument());
    expect(screen.getByTestId("scroller").scrollTop).toBe(LIST_OFFSET);
  });

  it("goes back to the whole list when the filter is cleared", () => {
    renderTab({ players: mixedSquad() });

    press("common.positionGroups.Goalkeeper");
    press("transfers.allPositions");

    expect(editButtons()).toHaveLength(4);
  });
});

describe("PlayersTab as a table", () => {
  const written = {
    ...emptyPlayer(),
    id: "a",
    name: "Ana",
    age: 26,
    nationality: "BR",
    overall: 72,
    value: 1_500_000,
  };
  const rowOf = (name: string) =>
    screen.getByText(name).closest('[role="listitem"]') as HTMLElement;
  const type = (label: string, value: string) =>
    fireEvent.change(screen.getByRole("spinbutton", { name: label }), { target: { value } });

  const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
  const openFilters = () =>
    fireEvent.click(screen.getByRole("button", { name: /^players\.filters/ }));

  afterEach(() =>
    useSettingsStore.setState({ currency: { code: "EUR", symbol: "€", exchange_rate: 1 } }),
  );

  /**
   * Given a package with a player on a broad position, a full back and a goalkeeper
   * When the "no exact position" choice is pressed
   * Then only the broad one is listed, and All brings everyone back.
   */
  it("finds the players left with only a broad position", () => {
    const squad = (["Defender", "LeftBack", "Goalkeeper"] as Position[]).map((position) => ({
      ...written,
      id: position,
      name: `${position} man`,
      position,
    }));
    renderTab({ players: squad });

    press("worldEditor.broadPositionOnly");
    expect(editButtons()).toHaveLength(1);
    expect(screen.getByText("Defender man")).toBeInTheDocument();

    press("transfers.allPositions");
    expect(editButtons()).toHaveLength(3);
  });

  /**
   * Given a list of one player
   * When the shortened column headings are read
   * Then each has the full word as its name, the nationality column's among them.
   */
  it("names each shortened column heading in full", () => {
    renderTab({ players: [written] });

    const named = [
      ["scouting.pos", "common.position"],
      ["common.ageShort", "common.age"],
      ["common.nationalityShort", "common.nationality"],
      ["common.ovr", "playerProfile.overall"],
    ];
    for (const [short, full] of named) {
      expect(screen.getByText(short)).toHaveAttribute("title", full);
    }
  });

  /**
   * Given a row, whose full name and club are drawn in a panel over the rows below
   * When the panel's rules are read
   * Then it lets the mouse through and is asked for by keyboard focus alone: rows touch, and a
   *      panel left open by a click would cover the next one and take its clicks.
   */
  it("shows the full-name panel for keyboard focus only, and lets clicks through", () => {
    renderTab({ players: [written] });

    const panel = rowOf("Ana").querySelector("[data-full]") as HTMLElement;
    expect(panel).toHaveClass(
      "after:pointer-events-none",
      "group-focus-visible:after:block",
      "group-has-focus-visible:after:block",
    );
    expect(panel).not.toHaveClass("group-focus-within:after:block");
  });

  /**
   * Given a package where no player has a photo
   * When the list is drawn
   * Then no room is given to pictures, and names have it.
   */
  it("draws no photo column when the package has no photos", () => {
    useAssetDataUrl.mockClear();
    renderTab({ players: [written], projectDir: "/pkg" });

    expect(useAssetDataUrl).not.toHaveBeenCalled();
  });

  /**
   * Given a package where one player has a photo and another none
   * When the list is drawn
   * Then every row has the column, so the names line up.
   */
  it("gives every row the photo column once any player has a photo", () => {
    useAssetDataUrl.mockClear();
    renderTab({
      players: [written, { ...written, id: "b", name: "Bo", photo: "photos/b.png" }],
      projectDir: "/pkg",
    });

    expect(useAssetDataUrl).toHaveBeenCalledWith(undefined, "/pkg");
    expect(useAssetDataUrl).toHaveBeenCalledWith("photos/b.png", "/pkg");
  });

  /**
   * Given a player with an age, a nationality, an overall and a value
   * When the list is read
   * Then his row shows each, named for a screen reader.
   */
  it("shows a player's figures in his row", () => {
    renderTab({ players: [written] });

    const row = rowOf("Ana");
    expect(row).toHaveTextContent("common.age: 26");
    // The rating chip says what it is and its tier, once.
    expect(row).toHaveTextContent("common.overallRatingTier value=72 tier=common.ratingTier.B");
    expect(row).not.toHaveTextContent("common.ovr");
    expect(row).toHaveTextContent("common.value: €1.5M");
    expect(within(row).getByRole("img", { name: "Brazil" })).toBeInTheDocument();
  });

  /**
   * Given a nationality written as a code there is no flag for
   * When the list is read
   * Then the code is shown as written.
   */
  it("shows a nationality with no flag as written", () => {
    renderTab({ players: [{ ...written, nationality: "XQZ" }] });

    expect(within(rowOf("Ana")).getByText("XQZ")).toBeInTheDocument();
  });

  /**
   * Given a nationality that happens to be the name of something every object inherits
   * When the list is read
   * Then his row is drawn with it as written, so the author can open it and put it right.
   */
  it("draws a row whose nationality is an inherited property's name", () => {
    renderTab({ players: [{ ...written, nationality: "constructor" }] });

    expect(within(rowOf("Ana")).getByText("constructor")).toBeInTheDocument();
  });

  /**
   * Given a player whose package writes no age, overall or value
   * When the list is read
   * Then each is a dash: the game will decide them.
   */
  it("shows a dash for what the package leaves to the game", () => {
    renderTab({ players: [{ ...emptyPlayer(), id: "a", name: "Ana" }] });

    const row = rowOf("Ana");
    expect(row).toHaveTextContent("common.age: —players.decidedByGame");
    expect(row).toHaveTextContent("common.ovr: —players.decidedByGame");
    expect(row).toHaveTextContent("common.value: —players.decidedByGame");
  });

  /**
   * Given a range that one player's missing figure cannot answer
   * When it is typed
   * Then he is not listed, and the list says how many were left out for that.
   */
  it("says how many a range left out because the game decides the figure", () => {
    renderTab({ players: [written, { ...emptyPlayer(), id: "b", name: "Bo" }] });
    expect(screen.queryByText(/players\.hiddenByGame/)).not.toBeInTheDocument();

    openFilters();
    type("players.filterOvrMin", "50");

    expect(editButtons()).toHaveLength(1);
    const count = screen.getByText("players.hiddenByGame count=1");
    // Above the rows, where it is seen however long the list is.
    const list = screen.getByRole("list", { name: "worldEditor.sectionPlayers" });
    expect(count.compareDocumentPosition(list) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  /**
   * Given a currency worth two to the base unit
   * When a value bound is typed
   * Then its box names the currency, and it is read in it, as the rows show a value.
   */
  it("reads a value bound in the player's currency", () => {
    useSettingsStore.setState({ currency: { code: "GBP", symbol: "£", exchange_rate: 2 } });
    renderTab({ players: [written] });

    openFilters();
    type("players.filterValueMin (£)", "2000000");
    expect(editButtons()).toHaveLength(1);

    type("players.filterValueMin (£)", "4000000");
    expect(editButtons()).toHaveLength(0);
  });

  /**
   * Given a value bound that a player meets
   * When the currency changes so that his shown value no longer meets it
   * Then he leaves the list.
   */
  it("filters values again when the currency changes", () => {
    renderTab({ players: [written] });
    openFilters();
    type("players.filterValueMin (€)", "1400000");
    expect(editButtons()).toHaveLength(1);

    act(() =>
      useSettingsStore.setState({ currency: { code: "GBP", symbol: "£", exchange_rate: 0.86 } }),
    );

    expect(editButtons()).toHaveLength(0);
  });

  /**
   * Given the third player of a package open in the form
   * When a search hides the one before him, then hides him, then is cleared
   * Then his row alone is announced as current wherever the list puts it, and none while he is hidden.
   */
  it("announces the open player's row, and only his, as current", () => {
    renderTab({
      players: ["Ana", "Bo Reyes", "Beth Reyes"].map((name, i) => ({
        ...written,
        id: `p${i}`,
        name,
      })),
      selectedIndex: 2,
    });
    const search = (text: string) =>
      fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchPlayers" }), {
        target: { value: text },
      });
    const current = () =>
      screen.getAllByRole("listitem").filter((row) => row.hasAttribute("aria-current"));

    search("reyes");
    expect(screen.getAllByRole("listitem")).toHaveLength(2);
    expect(current()).toEqual([rowOf("Beth Reyes")]);

    search("bo reyes");
    expect(current()).toEqual([]);

    search("");
    expect(current()).toEqual([rowOf("Beth Reyes")]);
  });

  /**
   * Given a row
   * When delete is pressed and then cancelled
   * Then focus moves to Cancel and back to Delete, never to nowhere.
   */
  it("keeps keyboard focus through a delete confirmation", () => {
    renderTab({ players: [written] });

    fireEvent.click(screen.getByTitle("worldEditor.deletePlayer"));
    expect(screen.getByTitle("common.cancel")).toHaveFocus();
    fireEvent.click(screen.getByTitle("common.cancel"));

    expect(screen.getByTitle("worldEditor.deletePlayer")).toHaveFocus();
  });

  /**
   * Given a package where two players share an id, and a delete asked of the first
   * When the search is replaced in one go, so the second takes his place in the list
   * Then nothing asks to be confirmed: the question was about the first player.
   */
  it("does not carry a delete question over to another player with the same id", () => {
    const onDelete = vi.fn();
    renderTab({ players: [written, { ...written, name: "Bo" }], onDelete });
    const search = (text: string) =>
      fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchPlayers" }), {
        target: { value: text },
      });

    search("ana");
    fireEvent.click(screen.getByTitle("worldEditor.deletePlayer"));
    expect(screen.getByTitle("common.confirmDelete")).toBeInTheDocument();
    search("bo");

    expect(rowOf("Bo")).toBeInTheDocument();
    expect(screen.queryByTitle("common.confirmDelete")).not.toBeInTheDocument();
    expect(onDelete).not.toHaveBeenCalled();
  });

  /**
   * Given two players who share an id, both listed
   * When the arrow key moves down from the first
   * Then focus is on the second: each is a row of his own.
   */
  it("moves between two players who share an id with the arrow keys", () => {
    renderTab({ players: [written, { ...written, name: "Bo" }] });
    rowOf("Ana").focus();

    fireEvent.keyDown(rowOf("Ana"), { key: "ArrowDown" });

    expect(rowOf("Bo")).toHaveFocus();
  });

  /**
   * Given a row
   * When its delete button is pressed
   * Then it asks first, and only the confirmation deletes.
   */
  it("asks before deleting from a row", () => {
    const onDelete = vi.fn();
    renderTab({ players: [written], onDelete });

    fireEvent.click(screen.getByTitle("worldEditor.deletePlayer"));
    expect(onDelete).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTitle("common.confirmDelete"));

    expect(onDelete).toHaveBeenCalledWith(0);
  });
});

describe("PlayersTab's look", () => {
  /**
   * Given the smallest interface scale, where a rem is 14px
   * When a row's buttons are drawn, before and after Delete is pressed
   * Then each is at least 24px each way, and the column holds the three of them
   */
  it("keeps every row button a 24px target at any scale", () => {
    renderTab({ players: players(1), onDuplicate: () => {} });
    const rowButtons = () => within(screen.getByRole("listitem")).getAllByRole("button");

    expect(rowButtons()).toHaveLength(3);
    for (const button of rowButtons()) expect(button).toHaveClass("min-h-[24px]", "min-w-[24px]");
    expect(screen.getByRole("listitem").firstElementChild?.className).toContain("max(4.5rem,72px)");

    fireEvent.click(screen.getByTitle("worldEditor.deletePlayer"));
    expect(rowButtons()).toHaveLength(2);
    for (const button of rowButtons()) expect(button).toHaveClass("min-h-[24px]", "min-w-[24px]");
  });
});

describe("PlayersTab deleting from a filtered list", () => {
  /** The list over players it can really lose, as the editor owns them. */
  function OwnedTab({ initial }: { initial: PlayerDef[] }) {
    const [owned, setOwned] = useState(initial);
    return (
      <div data-testid="scroller" data-scroll-container="">
        <PlayersTab
          players={owned}
          youthOnly={false}
          onAdd={() => {}}
          onEdit={() => {}}
          onDelete={(index) => setOwned((now) => now.filter((_, i) => i !== index))}
        />
        <p data-testid="left">{owned.map(({ name }) => name).join(",")}</p>
      </div>
    );
  }
  const squad = () => [
    { ...emptyPlayer(), id: "a", name: "Ana", position: "Goalkeeper" as Position },
    { ...emptyPlayer(), id: "b", name: "Bo", position: "Striker" as Position, youth: true },
    { ...emptyPlayer(), id: "c", name: "Cyd", position: "Striker" as Position },
    { ...emptyPlayer(), id: "d", name: "Dee", position: "Striker" as Position },
  ];
  const left = () => screen.getByTestId("left").textContent;
  const deleteFirstRow = () => {
    fireEvent.click(screen.getAllByTitle("worldEditor.deletePlayer")[0]);
    fireEvent.click(screen.getByTitle("common.confirmDelete"));
  };

  /**
   * Given seniors and a youth player in one package, filtered to the forwards
   * When the first forward listed, the third of the package, is deleted
   * Then he alone is gone, and focus is on the forward now in his place
   * When that one is deleted too
   * Then no row is left and focus is on Add, not lost
   */
  it("deletes the player shown, and moves focus to the next one", () => {
    render(<OwnedTab initial={squad()} />);
    fireEvent.click(screen.getByRole("button", { name: "common.positionGroups.Forward" }));
    expect(screen.getAllByRole("listitem")).toHaveLength(2);

    deleteFirstRow();
    expect(left()).toBe("Ana,Bo,Dee");
    expect(screen.getByText("Dee").closest('[role="listitem"]')).toHaveFocus();

    deleteFirstRow();
    expect(left()).toBe("Ana,Bo");
    expect(screen.getByRole("button", { name: "worldEditor.addPlayer" })).toHaveFocus();
  });
});

/** Given two players, when the second is open, then the first loses its transparent edge. */
it("keeps the editor player edge on the current record only", () => {
  renderTab({ players: players(2), selectedIndex: 1 });
  const list = within(screen.getByRole("list", { name: "worldEditor.sectionPlayers" }));
  const open = list.getByRole("listitem", { current: true });
  const idle = list.getByRole("listitem", { current: false });
  expect(open).toHaveTextContent("Player 1");
  expect(open.firstElementChild).toHaveClass("forced-colors:border-l-4");
  expect(idle.firstElementChild).toHaveClass("forced-colors:border-l-0");
});
