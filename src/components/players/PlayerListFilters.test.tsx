import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import type { PlayersPageQuery } from "../../services/playersService";
import PlayerListFilters from "./PlayerListFilters";

const positionTableState = vi.hoisted(() => ({ arrived: true }));

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  const { createPositionTable } = await import("../../lib/positionTable");
  const canned = cannedPositionsModule();
  return {
    ...canned,
    usePositionTable: () => {
      const arrived = canned.usePositionTable();
      return positionTableState.arrived ? arrived : createPositionTable([]);
    },
  };
});

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && "group" in opts && "selected" in opts
        ? `${key}:${String(opts.group)}:${String(opts.selected)}`
        : opts && "group" in opts
          ? `${key}:${String(opts.group)}`
          : key,
  }),
}));

const baseQuery: PlayersPageQuery = {
  search: null,
  position: null,
  positions: [],
  age_min: null,
  age_max: null,
  ovr_min: null,
  ovr_max: null,
  value_min: null,
  value_max: null,
  in_budget: false,
  scope: "all",
  team_id: null,
  status: "all",
  sort_key: "ovr",
  sort_asc: false,
  page: 1,
  page_size: 30,
};

const renderFilters = (
  query: Partial<PlayersPageQuery> = {},
  props: Partial<React.ComponentProps<typeof PlayerListFilters>> = {},
) => {
  const onChange = vi.fn();
  render(
    <PlayerListFilters
      query={{ ...baseQuery, ...query }}
      onChange={onChange}
      statusOptions={["all", "transfer", "loan"]}
      {...props}
    />,
  );
  return onChange;
};

/** The filters owned by a parent that keeps the query, as every screen does, so a press sees the last one. */
const renderOwned = (initial: Partial<PlayersPageQuery> = {}) => {
  const seen: PlayersPageQuery[] = [];
  function Owner() {
    const [query, setQuery] = useState<PlayersPageQuery>({ ...baseQuery, ...initial });
    seen.push(query);
    return (
      <PlayerListFilters
        query={query}
        onChange={(patch) => setQuery((current) => ({ ...current, ...patch }))}
        statusOptions={["all"]}
      />
    );
  }
  render(<Owner />);
  return () => seen[seen.length - 1].positions;
};

describe("PlayerListFilters", () => {
  /**
   * Given the search box
   * When something is typed
   * Then it is reported as the search, and an emptied box as null.
   */
  it("reports the search text, and null when it is cleared", () => {
    const onChange = renderFilters({ search: "ron" });
    const box = screen.getByPlaceholderText("players.searchPlaceholder");

    fireEvent.change(box, { target: { value: "ronal" } });
    fireEvent.change(box, { target: { value: "" } });

    expect(onChange).toHaveBeenNthCalledWith(1, { search: "ronal" });
    expect(onChange).toHaveBeenNthCalledWith(2, { search: null });
  });

  /**
   * Given no position chosen
   * When the defenders chip is pressed
   * Then every defender position is chosen, sent as the group shorthand so a player stored under
   *      the broad "Defender" still matches.
   */
  it("sends a whole group as the group shorthand", () => {
    const onChange = renderFilters();

    fireEvent.click(screen.getByRole("button", { name: "common.positionGroups.Defender" }));

    expect(onChange).toHaveBeenCalledWith({ positions: [{ group: "Defender" }] });
  });

  /**
   * Given the defenders group chosen
   * When the refinement panel opens and Centre Back is switched off
   * Then the remaining four are sent as exact positions.
   */
  it("narrows a group to exact positions in its refinement panel", () => {
    const positionsNow = renderOwned();

    fireEvent.click(screen.getByRole("button", { name: "common.positionGroups.Defender" }));
    fireEvent.click(screen.getByRole("button", { name: "common.positions.CenterBack" }));

    expect(positionsNow()).toEqual([
      { exact: "LeftBack" },
      { exact: "RightBack" },
      { exact: "LeftWingBack" },
      { exact: "RightWingBack" },
    ]);
  });

  /**
   * Given defenders and midfielders chosen, with no refinement panel open
   * When the defenders chip is pressed
   * Then the defenders are un-chosen and the midfielders stay, rather than the panel opening and
   *      the whole group being chosen again on the next press.
   */
  it("un-chooses a fully chosen group with its chip and leaves the others alone", () => {
    const positionsNow = renderOwned({
      positions: [{ group: "Defender" }, { group: "Midfielder" }],
    });

    fireEvent.click(screen.getByRole("button", { name: "common.positionGroups.Defender" }));

    expect(positionsNow()).toEqual([{ group: "Midfielder" }]);
  });

  /**
   * Given only some defenders chosen
   * When the defenders chip is pressed
   * Then the whole group is chosen and its panel opens, as before.
   */
  it("chooses the whole group when only part of it was chosen", () => {
    const positionsNow = renderOwned({ positions: [{ exact: "CenterBack" }] });

    fireEvent.click(screen.getByRole("button", { name: /positionGroupPartialSelection/ }));

    expect(positionsNow()).toEqual([{ group: "Defender" }]);
    expect(
      screen.getByRole("group", {
        name: "transfers.refinePositionGroup:common.positionGroups.Defender",
      }),
    ).toBeTruthy();
  });

  /**
   * Given the refinement panel is open with focus inside it
   * When Escape is pressed
   * Then the panel closes and focus returns to its chip.
   */
  it("closes the refinement on Escape and returns focus to its chip", () => {
    renderOwned();
    const chip = screen.getByRole("button", { name: "common.positionGroups.Midfielder" });
    chip.focus();
    fireEvent.click(chip);
    const inside = screen.getByRole("button", { name: "common.positions.CentralMidfielder" });
    inside.focus();

    fireEvent.keyDown(inside, { key: "Escape" });

    expect(screen.queryByRole("group", { name: /transfers.refinePositionGroup/ })).toBeNull();
    expect(chip).toHaveFocus();
  });

  /**
   * Given the refinement panel open over what comes after the chips
   * When focus moves on within the panel, is lost to another window, and then goes past the chips
   * Then only the last closes the panel, and focus stays where it went.
   */
  it("closes the refinement when focus moves past the position chips", () => {
    renderFilters();
    render(<button type="button">after</button>);
    fireEvent.click(screen.getByRole("button", { name: "common.positionGroups.Forward" }));
    const panel = () => screen.queryByRole("group", { name: /transfers.refinePositionGroup/ });

    screen.getByRole("button", { name: "common.positions.Striker" }).focus();
    screen.getByRole("button", { name: "common.positions.LeftWinger" }).focus();
    expect(panel()).toBeInTheDocument();

    fireEvent.blur(screen.getByRole("button", { name: "common.positions.LeftWinger" }));
    expect(panel()).toBeInTheDocument();

    const after = screen.getByRole("button", { name: "after" });
    act(() => after.focus());
    expect(panel()).not.toBeInTheDocument();
    expect(after).toHaveFocus();
  });

  /**
   * Given the range inputs
   * When a minimum age is typed and then cleared
   * Then it is reported as a number, then as null.
   */
  it("reports a range bound as a number, and null when cleared", () => {
    const typed = renderFilters();
    fireEvent.change(screen.getByLabelText("players.filterAgeMin"), { target: { value: "21" } });
    expect(typed).toHaveBeenCalledWith({ age_min: 21 });
  });

  /**
   * Given the range inputs
   * When a decimal age, an out-of-range rating and a negative number are typed
   * Then the request carries whole numbers inside the valid range: the backend reads ages as
   *      integers and ratings as 0-255, and a stray value would fail the whole page request.
   */
  it("sends whole numbers inside the valid range, whatever is typed", () => {
    const onChange = renderFilters();

    fireEvent.change(screen.getByLabelText("players.filterAgeMin"), { target: { value: "21.5" } });
    expect(onChange).toHaveBeenLastCalledWith({ age_min: 21 });

    fireEvent.change(screen.getByLabelText("players.filterOvrMin"), { target: { value: "300" } });
    expect(onChange).toHaveBeenLastCalledWith({ ovr_min: 100 });

    fireEvent.change(screen.getByLabelText("players.filterAgeMax"), { target: { value: "-4" } });
    expect(onChange).toHaveBeenLastCalledWith({ age_max: 0 });

    fireEvent.change(screen.getByLabelText("players.filterOvrMax"), { target: { value: "1e3" } });
    expect(onChange).toHaveBeenLastCalledWith({ ovr_max: 100 });
  });

  /**
   * Given a screen that offers the value range
   * When a minimum and then a maximum value are typed
   * Then each is reported as typed, in the box that names the player's currency.
   */
  it("reports the value bounds as typed", () => {
    const onChange = renderFilters({}, { showValue: true });

    fireEvent.change(screen.getByRole("spinbutton", { name: "players.filterValueMin (€)" }), {
      target: { value: "1500000" },
    });
    expect(onChange).toHaveBeenLastCalledWith({ value_min: 1_500_000 });

    fireEvent.change(screen.getByRole("spinbutton", { name: "players.filterValueMax (€)" }), {
      target: { value: "3000000" },
    });
    expect(onChange).toHaveBeenLastCalledWith({ value_max: 3_000_000 });
  });

  /**
   * Given a screen that offers the value range
   * When a figure longer than the backend can read as a whole number is typed in either box
   * Then it is held at the longest one it can, so the page request still goes through.
   */
  it.each([
    ["players.filterValueMin (€)", "value_min"],
    ["players.filterValueMax (€)", "value_max"],
  ])("holds %s at a figure the backend can read", (name, bound) => {
    const onChange = renderFilters({}, { showValue: true });

    fireEvent.change(screen.getByRole("spinbutton", { name }), { target: { value: "1e30" } });

    expect(onChange).toHaveBeenLastCalledWith({ [bound]: Number.MAX_SAFE_INTEGER });
  });

  /**
   * Given a maximum already set, for age and for value
   * When a higher minimum is typed for each
   * Then only the minimum is reported both times: neither range corrects the other end.
   */
  it("leaves the other end alone when the minimum goes above the maximum", () => {
    const onChange = renderFilters({ age_max: 20, value_max: 5 }, { showValue: true });

    fireEvent.change(screen.getByLabelText("players.filterAgeMin"), { target: { value: "30" } });
    expect(onChange).toHaveBeenLastCalledWith({ age_min: 30 });

    fireEvent.change(screen.getByRole("spinbutton", { name: "players.filterValueMin (€)" }), {
      target: { value: "9" },
    });
    expect(onChange).toHaveBeenLastCalledWith({ value_min: 9 });
  });

  /**
   * Given an age and a value already typed
   * When the filters are drawn
   * Then each box still has its name beside it: a number alone does not say what it bounds.
   */
  it("keeps each range box's name in sight once a number is typed", () => {
    renderFilters({ age_min: 21, value_min: 5 }, { showValue: true });

    for (const name of ["players.filterAgeMin", "players.filterValueMin (€)"]) {
      const label = screen.getByText(name);
      expect(label).toBeVisible();
      expect(label).toHaveAttribute("for", screen.getByRole("spinbutton", { name }).id);
    }
  });

  /**
   * Given a screen that does not ask for the value range, as the squad does not
   * When the filters are drawn
   * Then there is no value box: the screen would ignore what is typed in it.
   */
  it("offers no value range unless asked", () => {
    renderFilters();

    expect(
      screen.queryByRole("spinbutton", { name: /^players\.filterValue/ }),
    ).not.toBeInTheDocument();
  });

  it("reports an emptied range bound as null", () => {
    const cleared = renderFilters({ age_min: 21 });
    fireEvent.change(screen.getByLabelText("players.filterAgeMin"), { target: { value: "" } });
    expect(cleared).toHaveBeenCalledWith({ age_min: null });
  });

  /**
   * Given the "in budget" toggle is offered
   * When it is pressed
   * Then it is reported, and it shows whether it is on.
   */
  it("reports the in-budget toggle when offered, and hides it when not", () => {
    const onChange = renderFilters({ in_budget: false }, { showInBudget: true });
    const toggle = screen.getByRole("button", { name: "transfers.affordableOnly" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(toggle);

    expect(onChange).toHaveBeenCalledWith({ in_budget: true });
  });

  it("does not offer the in-budget toggle unless asked", () => {
    renderFilters();

    expect(screen.queryByRole("button", { name: "transfers.affordableOnly" })).toBeNull();
  });

  /**
   * Given the status chips of a screen
   * When one is pressed
   * Then it is reported as the status.
   */
  it("reports the chosen status", () => {
    const onChange = renderFilters();

    fireEvent.click(screen.getByRole("button", { name: "transfers.loan" }));

    expect(onChange).toHaveBeenCalledWith({ status: "loan" });
  });

  /**
   * Given the position table has not arrived, so no line is known and a group has no detailed
   *       members to select
   * When the filters render
   * Then no group chip is offered (pressing one would write a selection back without the detailed
   *      positions already chosen), and the All chip still works.
   */
  it("offers no position group chips until the position table arrives", () => {
    positionTableState.arrived = false;
    try {
      const onChange = renderFilters({ positions: [{ exact: "CenterBack" }] });

      expect(screen.queryByRole("button", { name: "common.positionGroups.Defender" })).toBeNull();
      const all = screen.getByRole("button", { name: "transfers.allPositions" });
      expect(all).toBeEnabled();
      fireEvent.click(all);
      expect(onChange).toHaveBeenCalledWith({ positions: [] });
    } finally {
      positionTableState.arrived = true;
    }
  });

  /**
   * Given a screen that does not fold its ranges, as the game's lists do not
   * When the filters are drawn
   * Then the boxes are there outright and there is no Filters button.
   */
  it("shows the ranges outright unless the screen folds them", () => {
    renderFilters();

    expect(screen.getByRole("spinbutton", { name: "players.filterAgeMin" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^players\.filters/ })).not.toBeInTheDocument();
  });

  /**
   * Given folded ranges, the value range among them
   * When Filters is pressed, then pressed again
   * Then the boxes come and go together and the button says which.
   */
  it("keeps folded ranges behind the Filters button", () => {
    renderFilters({}, { foldRanges: true, showValue: true });
    const button = screen.getByRole("button", { name: "players.filters" });
    const boxes = () => [
      screen.queryByRole("spinbutton", { name: "players.filterAgeMin" }),
      screen.queryByRole("spinbutton", { name: "players.filterValueMin (€)" }),
    ];
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(boxes()).toEqual([null, null]);

    fireEvent.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(boxes()).not.toContain(null);

    fireEvent.click(button);
    expect(boxes()).toEqual([null, null]);
  });

  /**
   * Given two folded bounds set, one of them a value bound
   * When the boxes are hidden
   * Then the button counts them and is drawn as on, so a short list is not taken for missing players.
   */
  it("says on the closed Filters button how many bounds are set", () => {
    renderFilters({ age_min: 18, value_max: 5 }, { foldRanges: true });

    expect(screen.getByRole("button", { name: "players.filters (2)" })).toHaveClass(
      "bg-selected-fill",
    );
  });

  /**
   * Given folded ranges with nothing set
   * When the filters are drawn
   * Then the Filters button shows no count and is not drawn as on.
   */
  it("leaves the Filters button plain while no bound is set", () => {
    renderFilters({ search: "a" }, { foldRanges: true });

    expect(screen.getByRole("button", { name: "players.filters" })).not.toHaveClass(
      "bg-selected-fill",
    );
  });

  /**
   * Given a screen with a position choice of its own
   * When it is pressed
   * Then the screen hears that it was chosen.
   */
  it("offers a screen's own position choice beside the groups", () => {
    const choose = vi.fn();
    renderFilters({}, { positionChoice: { label: "no exact", pressed: false, onChange: choose } });
    const button = screen.getByRole("button", { name: "no exact" });
    expect(button).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(button);

    expect(choose).toHaveBeenCalledWith(true);
  });

  /**
   * Given the screen's own position choice chosen
   * When All is pressed
   * Then All was not shown as chosen, and the choice is dropped with the groups.
   */
  it("drops the screen's own position choice with All", () => {
    const choose = vi.fn();
    const onChange = renderFilters(
      {},
      { positionChoice: { label: "no exact", pressed: true, onChange: choose } },
    );
    const all = screen.getByRole("button", { name: "transfers.allPositions" });
    expect(all).toHaveAttribute("aria-pressed", "false");

    fireEvent.click(all);

    expect(choose).toHaveBeenCalledWith(false);
    expect(onChange).toHaveBeenCalledWith({ positions: [] });
  });

  /**
   * Given folded ranges
   * When they are opened
   * Then the boxes come next after their button, before the position chips, so Tab reaches them.
   */
  it("puts the opened boxes straight after the Filters button", () => {
    renderFilters({}, { foldRanges: true, trailing: <button type="button">export</button> });
    fireEvent.click(screen.getByRole("button", { name: "players.filters" }));

    const box = screen.getByRole("spinbutton", { name: "players.filterAgeMin" });
    const all = screen.getByRole("button", { name: "transfers.allPositions" });
    expect(box.compareDocumentPosition(all) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});

/** Given just centre backs, when the groups render, then the mixed chip keeps its count legible. */
it("highlights a partially chosen position group", () => {
  renderFilters({ positions: [{ exact: "CenterBack" }] });
  const group = screen.getByRole("button", { name: /positionGroupPartialSelection/ });
  expect(group).toHaveAttribute("aria-pressed", "mixed");
  expect(group).toHaveClass("forced-colors:bg-[Highlight]", "forced-colors:**:text-inherit!");
  expect(
    screen.getByRole("button", { name: "transfers.allPositions", pressed: false }),
  ).toHaveClass("forced-colors:bg-[ButtonFace]");
});
