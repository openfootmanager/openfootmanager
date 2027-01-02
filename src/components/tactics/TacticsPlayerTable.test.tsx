import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";
import type { PlayerData } from "../../store/gameStore";
import type { TacticsLineup } from "../../store/generated/TacticsLineup";
import TacticsPlayerTable from "./TacticsPlayerTable";

beforeAll(async () => {
  await i18nReady;
});

vi.mock("../../hooks/useMoraleBands", () => ({
  useMoraleBands: () => ({ 70: { label_key: "tactics.moraleLevels.poor", tone: "low" } }),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, fallback?: string | Record<string, unknown>) => {
      if (typeof fallback === "string") return fallback;
      if (typeof fallback?.defaultValue === "string") return fallback.defaultValue;
      return key;
    },
    i18n: { language: "en" },
  }),
}));

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const player = (id: string, position: string, overrides: Partial<PlayerData> = {}): PlayerData =>
  ({
    id,
    match_name: id.toUpperCase(),
    full_name: `Player ${id}`,
    position,
    natural_position: position,
    alternate_positions: [],
    condition: 90,
    morale: 70,
    injury: null,
    match_day_eligible: true,
    team_id: "club",
    attributes: {},
    jersey_number: null,
    ...overrides,
  }) as unknown as PlayerData;

const gk = player("gk", "Goalkeeper", { jersey_number: 1 });
const st = player("st", "Striker");
const sub1 = player("sub1", "CenterBack");
const sub2 = player("sub2", "Striker");
const hurt = player("hurt", "Striker", {
  injury: { name: "Knock", days_remaining: 4 },
  match_day_eligible: false,
});

const lineup: TacticsLineup = {
  formation: "4-4-2",
  eleven: [
    {
      position: "Goalkeeper",
      player_id: "gk",
      role: "SweeperKeeper",
      familiarity: "natural",
      can_become: ["Goalkeeper"],
    },
    {
      position: "LeftBack",
      player_id: "st",
      role: "Standard",
      familiarity: "out_of_position",
      can_become: ["LeftBack", "CenterBack", "RightBack", "LeftWingBack", "RightWingBack"],
    },
  ],
  // The match ranks sub2 above sub1.
  slot_positions: ["Goalkeeper", "LeftBack"],
  substitutes: ["sub2", "sub1"],
  reserves: ["hurt"],
};

function renderTable(overrides: Partial<Parameters<typeof TacticsPlayerTable>[0]> = {}) {
  const handlers = {
    onTacticalSelect: vi.fn(),
    onRoleChange: vi.fn(),
    onSlotPositionChange: vi.fn(),
    onOpenPlayerProfile: vi.fn(),
    onPromoteBench: vi.fn(),
    onDemoteStarter: vi.fn(),
    onClearSelection: vi.fn(),
    onAssignBestFit: vi.fn(),
  };
  render(
    <TacticsPlayerTable
      starters={[gk, st]}
      others={[sub1, sub2, hurt]}
      slotPositions={["Goalkeeper", "LeftBack"]}
      lineup={lineup}
      selectedPlayerId={null}
      comparePlayerId={null}
      {...handlers}
      {...overrides}
    />,
  );
  return handlers;
}

describe("TacticsPlayerTable", () => {
  /** Given a supplied grade for 70, when the lineup opens, then the numeric cells name that grade. */
  it("names the supplied morale level", () => {
    renderTable();
    expect(screen.getAllByRole("img", { name: "70 · Poor" })[0]).toHaveClass("text-tone-low");
  });

  /**
   * Given the table
   * When it is drawn
   * Then it is a named table whose rows are grouped Starting eleven, Substitutes and Reserves.
   */
  it("groups the rows into the eleven, the substitutes and the reserves", () => {
    renderTable();

    const table = screen.getByRole("table", { name: "tactics.playerTable" });
    // Each section is a row group of its own, opened by a row-group header (found by role and name).
    const groupOf = (name: string) => {
      const header = within(table).getByRole("rowheader", { name });
      return screen.getAllByRole("rowgroup").find((group) => group.contains(header));
    };
    expect(
      within(groupOf("preMatch.startingXI") as HTMLElement).getByTestId("xi-row-gk"),
    ).toBeTruthy();
    expect(
      within(groupOf("preMatch.substitutes") as HTMLElement).getByTestId("bench-player-sub1"),
    ).toBeTruthy();
    expect(
      within(groupOf("tactics.reserves") as HTMLElement).getByTestId("bench-player-hurt"),
    ).toBeTruthy();
  });

  /**
   * Given the table, which folds Playable positions and Condition out of its columns when it is
   *       narrow (a 960 window)
   * When a row's details are opened
   * Then the details hold those two and only those two, so folding a column never loses it.
   */
  it("keeps Playable positions and Condition in the row's details when they fold", () => {
    renderTable();
    const row = screen.getByTestId("xi-row-gk");

    fireEvent.click(within(row).getByRole("button", { name: "common.detailsFor" }));

    const details = row.nextElementSibling as HTMLElement;
    expect(details).not.toHaveAttribute("hidden");
    expect(within(details).getByText("tactics.playablePositions")).toBeInTheDocument();
    expect(within(details).getByText("common.condition")).toBeInTheDocument();
    expect(within(details).queryByText("common.morale")).toBeNull();
    expect(within(details).queryByText("tactics.playerRoleLabel")).toBeNull();
  });

  /**
   * Given a striker the backend says is out of position at left-back
   * When the table is drawn
   * Then his row says so in words, not only in colour; the natural keeper's row doesn't.
   */
  it("says in words when a starter is out of position", () => {
    renderTable();

    expect(
      within(screen.getByTestId("xi-row-st")).getByText("squad.outOfPosition"),
    ).toBeInTheDocument();
    expect(within(screen.getByTestId("xi-row-gk")).queryByText("squad.outOfPosition")).toBeNull();
  });

  /**
   * Given the keeper's row
   * When its role is changed to a ball-playing keeper
   * Then the table asks for that role for him; the roles offered are the keeper slot's.
   */
  it("changes a starter's role from his slot's roles", () => {
    const handlers = renderTable();

    fireEvent.click(screen.getByRole("combobox", { name: "tactics.playerRoleLabel: GK" }));
    expect(screen.queryByRole("option", { name: "tactics.playerRoles.Poacher" })).toBeNull();
    fireEvent.click(screen.getByRole("option", { name: "tactics.playerRoles.BallPlayingKeeper" }));

    expect(handlers.onRoleChange).toHaveBeenCalledWith("gk", "BallPlayingKeeper");
  });

  /**
   * Given a striker deployed at left-back (his slot's position is LeftBack, his own is Striker)
   * When his role is changed
   * Then the roles offered are the left-back slot's, not a striker's: wing-back is offered and the
   *      poacher is not, and the table asks for the wing-back role for him.
   */
  it("offers a starter the roles of the slot he stands in, not of his own position", () => {
    const handlers = renderTable();

    fireEvent.click(screen.getByRole("combobox", { name: "tactics.playerRoleLabel: ST" }));
    expect(screen.queryByRole("option", { name: "tactics.playerRoles.Poacher" })).toBeNull();
    fireEvent.click(screen.getByRole("option", { name: "tactics.playerRoles.WingBack" }));

    expect(handlers.onRoleChange).toHaveBeenCalledWith("st", "WingBack");
  });

  /**
   * Given a striker deployed at left-back, whose slot the backend says may take any defender's
   *       position
   * When the position of his slot is changed to centre-back
   * Then the table asks for that move of his slot (the second), and offers only the slot's line:
   *      no midfield position.
   */
  it("moves a starter's slot to another position of its line", () => {
    const handlers = renderTable();

    fireEvent.click(screen.getByRole("combobox", { name: "tactics.slotPositionLabel: ST" }));
    expect(screen.queryByRole("option", { name: "CM" })).toBeNull();
    fireEvent.click(screen.getByRole("option", { name: "CB" }));

    expect(handlers.onSlotPositionChange).toHaveBeenCalledWith(1, "CenterBack");
  });

  /**
   * Given the select of the striker's slot (at left-back)
   * When the list is opened and the position he already has is chosen again
   * Then no move is asked for: choosing what is already there changes nothing.
   */
  it("asks for no move when the slot's own position is chosen again", () => {
    const handlers = renderTable();

    fireEvent.click(screen.getByRole("combobox", { name: "tactics.slotPositionLabel: ST" }));
    fireEvent.click(screen.getByRole("option", { name: "LB" }));

    expect(handlers.onSlotPositionChange).not.toHaveBeenCalled();
  });

  /**
   * Given a lineup whose list for a slot does not hold the position the slot shows (a stale or
   *       partial answer), and the select of a slot that does
   * When the table is drawn
   * Then the slot that does not hold it shows its position as text, not a select that would say
   *      another position; and the select of the other carries the full position name as its title.
   */
  it("shows a position its list does not hold as text, and names the position in the title", () => {
    const stale: TacticsLineup = {
      ...lineup,
      eleven: lineup.eleven.map((slot) =>
        slot.player_id === "gk" ? { ...slot, can_become: ["Goalkeeper", "Defender"] } : slot,
      ),
    };
    renderTable({
      lineup: {
        ...stale,
        eleven: stale.eleven.map((slot) =>
          slot.player_id === "gk" ? { ...slot, position: "Midfielder" } : slot,
        ),
      },
    });

    expect(screen.queryByRole("combobox", { name: "tactics.slotPositionLabel: GK" })).toBeNull();
    const striker = screen.getByRole("combobox", { name: "tactics.slotPositionLabel: ST" });
    expect(striker.getAttribute("title")).toContain("Back");
  });

  /**
   * Given the keeper (his slot may only be a goalkeeper's), a substitute and a reserve
   * When the table is drawn
   * Then none has a position to choose: the keeper's shows as plain text, and the bench has none.
   */
  it("offers no position choice for a slot with one position, nor on the bench", () => {
    renderTable();

    expect(screen.queryByRole("combobox", { name: /tactics\.slotPositionLabel: GK/ })).toBeNull();
    expect(screen.queryByRole("combobox", { name: /tactics\.slotPositionLabel: SUB/ })).toBeNull();
    // His position is still drawn (the row's badge draws it too, so more than one element says GK).
    expect(within(screen.getByTestId("xi-row-gk")).getAllByText("GK").length).toBeGreaterThan(0);
  });

  /**
   * Given a table whose backend lineup has not answered
   * When it is drawn
   * Then no starter's position can be chosen: what a slot may become is the backend's to say.
   */
  it("offers no position choice until the backend's lineup has answered", () => {
    renderTable({ lineup: null });

    expect(screen.queryByRole("combobox", { name: /tactics\.slotPositionLabel/ })).toBeNull();
  });

  /**
   * Given a fit substitute's row
   * When its actions button is pressed and "Promote to lineup" is chosen from the menu it opens
   * Then the table asks for that substitute to be promoted; the menu also offers his profile.
   */
  it("opens a row's menu from its actions button and runs the item chosen", () => {
    const handlers = renderTable();

    const button = within(screen.getByTestId("bench-player-sub1")).getByRole("button", {
      name: "common.playerActions",
    });
    expect(button).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(button);

    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("menuitem", { name: "squad.viewProfile" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("menuitem", { name: "tactics.promoteToLineup" }));
    expect(handlers.onPromoteBench).toHaveBeenCalledWith("sub1");
  });

  /**
   * Given a starter and a substitute
   * When each one's name is pressed
   * Then each is picked for a swap from his own section.
   */
  it("picks a starter or a substitute for a swap from his name", () => {
    const handlers = renderTable();

    fireEvent.click(screen.getByTestId("xi-player-gk"));
    fireEvent.click(screen.getByTestId("pitch-bench-player-sub1"));

    expect(handlers.onTacticalSelect).toHaveBeenNthCalledWith(1, "gk", "xi");
    expect(handlers.onTacticalSelect).toHaveBeenNthCalledWith(2, "sub1", "bench");
  });

  /**
   * Given a fit substitute and an injured reserve
   * When the table is drawn
   * Then nobody can be dragged (the pitch only shows the eleven; a change is two picks), and the
   *      reserve's injury is shown by his name.
   */
  it("offers no dragging and shows a reserve's injury by his name", () => {
    renderTable();

    expect(screen.getByTestId("pitch-bench-player-sub1")).not.toHaveAttribute("draggable");
    expect(screen.getByTestId("pitch-bench-player-hurt")).not.toHaveAttribute("draggable");
    expect(within(screen.getByTestId("bench-player-hurt")).getByText("Knock")).toBeInTheDocument();
  });

  /**
   * Given a starter in the table
   * When his context menu is opened and "Assign best fit" is chosen
   * Then the table asks for his best slot (the pitch used to be where that was offered).
   */
  it("offers a starter the best slot from his context menu", () => {
    const handlers = renderTable();

    fireEvent.contextMenu(screen.getByTestId("xi-row-st"));
    fireEvent.click(screen.getByRole("menuitem", { name: "tactics.assignBestFit" }));

    expect(handlers.onAssignBestFit).toHaveBeenCalledWith("st");
  });

  /**
   * Given the table, picked player and all
   * When it is drawn
   * Then the table scrolls inside itself and the picked player's row is marked.
   */
  it("scrolls inside itself and marks the picked player's row", () => {
    renderTable({ selectedPlayerId: "st" });

    expect(screen.getByRole("table").parentElement).toHaveClass("overflow-auto", "h-full");
    expect(screen.getByTestId("xi-row-st")).toHaveAttribute("data-accent", "selected");
    expect(screen.getByTestId("xi-player-st")).toHaveAttribute("aria-pressed", "true");
  });
});

/** Given a starter and a substitute for comparison, when drawn, then both choices are pressed. */
it("marks both sides of a proposed swap", () => {
  renderTable({ selectedPlayerId: "st", comparePlayerId: "sub1" });
  const first = screen.getByRole("button", { name: /ST/, pressed: true });
  expect(first.closest("tr")).toHaveClass("forced-colors:outline-2");
  const compared = screen.getByRole("button", { name: /SUB1/, pressed: true });
  const other = screen.getByRole("button", { name: /SUB2/, pressed: false });
  expect(compared.closest("tr")).toHaveClass("forced-colors:outline-2");
  expect(other.closest("tr")).not.toHaveClass("forced-colors:outline-2");
});
