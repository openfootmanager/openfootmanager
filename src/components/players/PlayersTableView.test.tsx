import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { formatVal } from "../../lib/valueFormatting";
import type { PlayerSummary, PlayersPageQuery } from "../../services/playersService";
import PlayersTableView from "./PlayersTableView";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));
vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});
vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

const query = { sort_key: "ovr", sort_asc: false, page: 1, page_size: 30 } as PlayersPageQuery;

function renderTable(onSort = vi.fn(), items: PlayerSummary[] = []) {
  render(
    <PlayersTableView
      items={items}
      query={query}
      onSort={onSort}
      contextItemsFor={() => []}
      onSelectPlayer={vi.fn()}
      onSelectTeam={vi.fn()}
      total={items.length}
      fetchError={null}
      page={1}
      pageSize={30}
      totalPages={1}
      onPage={vi.fn()}
    />,
  );
  return onSort;
}

describe("PlayersTableView", () => {
  /**
   * Given a free agent in the table
   * When the player's name is activated as a button
   * Then the profile opens once without requiring a mouse click on the row.
   */
  it("opens a free agent's profile from the name button", () => {
    const onSelectPlayer = vi.fn();
    const player: PlayerSummary = {
      id: "free-agent",
      full_name: "Alex Morgan",
      match_name: "A. Morgan",
      date_of_birth: "2000-01-01",
      age: 26,
      wage: { kind: "hidden" },
      nationality: "GB",
      position: "Forward",
      natural_position: "Forward",
      team_id: null,
      team_name: null,
      market_value: 1000,
      market_value_to: null,
      ovr: null,
      transfer_listed: false,
      loan_listed: false,
      injured: false,
      retired: false,
      media: { face: null },
    };
    render(
      <PlayersTableView
        items={[player]}
        query={query}
        onSort={vi.fn()}
        contextItemsFor={() => []}
        onSelectPlayer={onSelectPlayer}
        onSelectTeam={vi.fn()}
        total={1}
        fetchError={null}
        page={1}
        pageSize={30}
        totalPages={1}
        onPage={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "A. Morgan" }));
    expect(onSelectPlayer).toHaveBeenCalledExactlyOnceWith("free-agent");
  });

  const SORTABLE = [
    ["common.position", "position"],
    ["common.name", "name"],
    ["common.age", "age"],
    ["common.team", "team"],
    ["common.value", "value"],
    ["common.ovr", "ovr"],
  ] as const;

  /**
   * Given a row for a player the club does not know, whose value arrives as a range
   * When the table is shown
   * Then the value cell holds both ends.
   */
  it("shows the range of a stranger's value", () => {
    renderTable(vi.fn(), [
      {
        id: "stranger",
        full_name: "Far Away",
        match_name: "F. Away",
        date_of_birth: "2000-01-01",
        age: 26,
        wage: { kind: "hidden" },
        nationality: "GB",
        position: "Midfielder",
        natural_position: "Midfielder",
        team_id: null,
        team_name: null,
        market_value: 2_000_000,
        market_value_to: 3_000_000,
        ovr: null,
        transfer_listed: false,
        loan_listed: false,
        injured: false,
        retired: false,
        media: { face: null },
      },
    ]);

    expect(screen.getByText(`${formatVal(2_000_000)}–${formatVal(3_000_000)}`)).toBeInTheDocument();
  });

  /**
   * Given the table
   * When each sortable header's button is pressed
   * Then the list is asked to sort by that column: position, name, age, team, value, rating.
   */
  it("sorts by the column whose header button is pressed", () => {
    const onSort = renderTable();

    for (const [label] of SORTABLE) {
      fireEvent.click(screen.getByRole("button", { name: label }));
    }

    expect(onSort.mock.calls.map(([key]) => key)).toEqual(SORTABLE.map(([, key]) => key));
  });

  /**
   * Given the table, whose headers a keyboard user must be able to reach
   * When the headers are read
   * Then each sortable header holds a real button (so Tab reaches it and Enter or Space press
   *      it), and a header that does not sort (nationality, status) holds none.
   */
  it("makes every sortable header a button and no other header one", () => {
    renderTable();

    for (const [label] of SORTABLE) {
      const header = screen.getByRole("columnheader", { name: label });
      const button = within(header).getByRole("button", { name: label });
      expect(button.tagName).toBe("BUTTON");
      expect(button).not.toHaveAttribute("tabindex", "-1");
    }
    for (const label of ["common.nationality", "common.status"]) {
      expect(
        within(screen.getByRole("columnheader", { name: label })).queryByRole("button"),
      ).toBeNull();
    }
  });

  /**
   * Given a sortable header
   * When its padding is read
   * Then the padding is on the button, which fills the cell, so a click in the cell's padding
   *      sorts; the cell carries none (it would be doubled).
   */
  it("gives each sortable header's padding to its button", () => {
    renderTable();

    for (const [label] of SORTABLE) {
      const header = screen.getByRole("columnheader", { name: label });
      expect(header.className).not.toMatch(/(?:^|\s)p[xy]-/);
      expect(within(header).getByRole("button", { name: label })).toHaveClass(
        "w-full",
        "px-4",
        "py-3",
      );
    }
  });

  /**
   * Given the list sorted by rating, highest first
   * When the headers are read
   * Then the rating header says "descending" and no other header carries a sort state.
   */
  it("states the sort on the sorted column's header", () => {
    renderTable();

    expect(screen.getByRole("columnheader", { name: "common.ovr" })).toHaveAttribute(
      "aria-sort",
      "descending",
    );
    for (const [label] of SORTABLE.filter(([, key]) => key !== "ovr")) {
      expect(screen.getByRole("columnheader", { name: label })).not.toHaveAttribute("aria-sort");
    }
  });

  /**
   * Given no players and no load error, and then a load error
   * When the table renders
   * Then it says no one matched in the first case, and not in the second.
   */
  it("says nothing matched only when the load did not fail", () => {
    const { unmount } = render(
      <PlayersTableView
        items={[]}
        query={query}
        onSort={vi.fn()}
        contextItemsFor={() => []}
        onSelectPlayer={vi.fn()}
        onSelectTeam={vi.fn()}
        total={0}
        fetchError={null}
        page={1}
        pageSize={30}
        totalPages={1}
        onPage={vi.fn()}
      />,
    );
    expect(screen.getByText("players.noMatch")).toBeInTheDocument();
    unmount();

    render(
      <PlayersTableView
        items={[]}
        query={query}
        onSort={vi.fn()}
        contextItemsFor={() => []}
        onSelectPlayer={vi.fn()}
        onSelectTeam={vi.fn()}
        total={0}
        fetchError="offline"
        page={1}
        pageSize={30}
        totalPages={1}
        onPage={vi.fn()}
      />,
    );
    expect(screen.queryByText("players.noMatch")).toBeNull();
  });
});
