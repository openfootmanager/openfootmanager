import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { MatchModeType } from "../../hooks/useAdvanceTime";
import { resetPositionGroupsCache } from "../../hooks/usePositionGroups";
import { getPositionGroups } from "../../services/positionService";
import type { PlayerData } from "../../store/gameStore";
import { createTeam } from "../../test-utils/factories";
import DashboardHeader, { type DashboardMatchModeMeta } from "./DashboardHeader";

vi.mock("../../services/positionService", () => ({
  getPositionGroups: vi.fn(async () => []),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    // Honours defaultValue, as the real t does. translatePositionAbbreviation
    // relies on it to fall back to the position code, so a mock that ignored
    // it would render raw translation keys as badge text.
    t: (key: string, options?: { defaultValue?: string }) => {
      if (key === "dashboard.noResults") return "No results";
      if (key === "dashboard.searchPlayers") return "Players";
      if (key === "dashboard.searchTeams") return "Teams";
      if (key === "dashboard.searchPlaceholder") return "Search";
      if (key === "dashboard.saveGame") return "Save game";
      if (key === "common.save") return "Save";
      if (key === "dashboard.continue") return "Continue";
      if (key === "endOfSeason.seasonComplete") return "Season Complete";
      if (key === "dashboard.matchModeMenu") return "Choose match mode";
      if (key === "common.back") return "Back";
      if (key === "squad.viewProfile") return "View profile";
      if (key === "common.viewTeam") return "View team";
      return options?.defaultValue ?? key;
    },
  }),
}));

vi.mock("../ui", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../ui")>();

  return {
    ...actual,
    ThemeToggle: () => <div data-testid="theme-toggle" />,
  };
});

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-1",
    full_name: "John Striker",
    match_name: "J. Striker",
    team_id: "team-1",
    position: "Forward",
    natural_position: "Forward",
    date_of_birth: "2000-01-01",
    nationality: "GB",
    market_value: 1000000,
    condition: 100,
    ...overrides,
  } as PlayerData;
}

/** Focuses the header's search field and types into it, as a player does. */
function typeInSearch(text: string) {
  const field = screen.getByRole("textbox", { name: "common.search" });
  fireEvent.focus(field);
  fireEvent.change(field, { target: { value: text } });
}

function createModeMeta(): Record<MatchModeType, DashboardMatchModeMeta> {
  return {
    live: {
      desc: "Live",
      icon: <span>L</span>,
      label: "Live",
    },
    spectator: {
      desc: "Spectator",
      icon: <span>S</span>,
      label: "Spectator",
    },
    delegate: {
      desc: "Delegate",
      icon: <span>D</span>,
      label: "Delegate",
    },
  };
}

describe("DashboardHeader", () => {
  it("offers context menu actions for player search results", () => {
    const onSelectSearchPlayer = vi.fn();
    const onSelectSearchTeam = vi.fn();
    const teams = [createTeam()];

    render(
      <DashboardHeader
        title="Dashboard"
        currentDate="2026-08-10"
        currentDateShort="2026-08-10"
        hasProfileHistory={false}
        hasMatchToday={false}
        isAdvancing={false}
        isUnemployed={false}
        isSaving={false}
        matchMode="live"
        players={[createPlayer()]}
        modeMeta={createModeMeta()}
        onBack={vi.fn()}
        onContinue={vi.fn()}
        onSave={vi.fn()}
        onSelectMatchMode={vi.fn()}
        onSelectSearchPlayer={onSelectSearchPlayer}
        onSelectSearchTeam={onSelectSearchTeam}
        onSkipToMatchDay={vi.fn()}
        onToggleContinueMenu={vi.fn()}
        saveFlash={false}
        seasonComplete={false}
        showContinueMenu={false}
        teams={teams}
      />,
    );

    typeInSearch("jo");
    fireEvent.contextMenu(screen.getByTestId("dashboard-search-player-player-1"));
    fireEvent.click(screen.getByRole("menuitem", { name: "View team" }));

    expect(onSelectSearchTeam).toHaveBeenCalledWith("team-1");
    expect(onSelectSearchPlayer).not.toHaveBeenCalled();
  });

  /**
   * Given the header's Continue button, which has a chevron half that opens the match-mode menu
   * When that half is looked up by what a screen reader announces
   * Then it is named (the translated "Choose match mode") and shows a focus ring.
   */
  it("names the Continue dropdown toggle and gives it a focus ring", () => {
    render(
      <DashboardHeader
        title="Dashboard"
        currentDate="2026-08-10"
        currentDateShort="2026-08-10"
        hasProfileHistory={false}
        hasMatchToday={false}
        isAdvancing={false}
        isUnemployed={false}
        isSaving={false}
        matchMode="live"
        players={[]}
        modeMeta={createModeMeta()}
        onBack={vi.fn()}
        onContinue={vi.fn()}
        onSave={vi.fn()}
        onSelectMatchMode={vi.fn()}
        onSelectSearchPlayer={vi.fn()}
        onSelectSearchTeam={vi.fn()}
        onSkipToMatchDay={vi.fn()}
        onToggleContinueMenu={vi.fn()}
        saveFlash={false}
        seasonComplete={false}
        showContinueMenu={false}
        teams={[]}
      />,
    );

    expect(screen.getByRole("button", { name: "Choose match mode" })).toHaveClass(
      "focus-visible:ring-focus",
    );
  });

  /**
   * Given a profile open, so there is somewhere to go back to
   * When the manager uses the header's Back, the only Back on screen
   * Then it is found by its name and it goes back
   */
  it("offers a named Back that goes back when there is history", () => {
    const onBack = vi.fn();
    const teams = [createTeam()];

    render(
      <DashboardHeader
        title="J. Smith"
        currentDate="2026-08-10"
        currentDateShort="2026-08-10"
        hasProfileHistory
        hasMatchToday={false}
        isAdvancing={false}
        isUnemployed={false}
        isSaving={false}
        matchMode="live"
        players={[]}
        modeMeta={createModeMeta()}
        onBack={onBack}
        onContinue={vi.fn()}
        onSave={vi.fn()}
        onSelectMatchMode={vi.fn()}
        onSelectSearchPlayer={vi.fn()}
        onSelectSearchTeam={vi.fn()}
        onSkipToMatchDay={vi.fn()}
        onToggleContinueMenu={vi.fn()}
        saveFlash={false}
        seasonComplete={false}
        showContinueMenu={false}
        teams={teams}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Back" }));

    expect(onBack).toHaveBeenCalledTimes(1);
  });

  // `position` is held at a legacy bucket that matches none of these rows, so only a read of
  // `natural_position` can pass. The badge is toned by the group the backend names for the
  // position (the mocked table below), the same way every other badge in the app is.
  it.each([
    ["Goalkeeper", "GK", "bg-accent-100", "Goalkeeper"],
    ["Defender", "DEF", "bg-primary-100", "Defender"],
    ["RightBack", "RB", "bg-primary-100", "Defender"],
    ["CenterBack", "CB", "bg-primary-100", "Defender"],
    ["LeftBack", "LB", "bg-primary-100", "Defender"],
    ["RightWingBack", "RWB", "bg-primary-100", "Defender"],
    ["LeftWingBack", "LWB", "bg-primary-100", "Defender"],
    ["Midfielder", "MID", "bg-positive-tint", "Midfielder"],
    ["DefensiveMidfielder", "DM", "bg-positive-tint", "Midfielder"],
    ["CentralMidfielder", "CM", "bg-positive-tint", "Midfielder"],
    ["AttackingMidfielder", "AM", "bg-positive-tint", "Midfielder"],
    ["RightMidfielder", "RM", "bg-positive-tint", "Midfielder"],
    ["LeftMidfielder", "LM", "bg-positive-tint", "Midfielder"],
    ["Forward", "FWD", "bg-danger-tint", "Forward"],
    ["RightWinger", "RW", "bg-danger-tint", "Forward"],
    ["LeftWinger", "LW", "bg-danger-tint", "Forward"],
    ["Striker", "ST", "bg-danger-tint", "Forward"],
  ])(
    "badges a %s the same way the rest of the app does",
    async (position, abbreviation, expectedClass, group) => {
      resetPositionGroupsCache();
      vi.mocked(getPositionGroups).mockResolvedValue([{ position, group, rank: 0 }]);
      const teams = [createTeam()];

      render(
        <DashboardHeader
          title="Dashboard"
          currentDate="2026-08-10"
          currentDateShort="2026-08-10"
          hasProfileHistory={false}
          hasMatchToday={false}
          isAdvancing={false}
          isUnemployed={false}
          isSaving={false}
          matchMode="live"
          players={[createPlayer({ position: "Midfielder", natural_position: position })]}
          modeMeta={createModeMeta()}
          onBack={vi.fn()}
          onContinue={vi.fn()}
          onSave={vi.fn()}
          onSelectMatchMode={vi.fn()}
          onSelectSearchPlayer={vi.fn()}
          onSelectSearchTeam={vi.fn()}
          onSkipToMatchDay={vi.fn()}
          onToggleContinueMenu={vi.fn()}
          saveFlash={false}
          seasonComplete={false}
          showContinueMenu={false}
          teams={teams}
        />,
      );

      typeInSearch("jo");
      await waitFor(() =>
        expect(screen.getByText(abbreviation).parentElement).toHaveClass(expectedClass),
      );
    },
  );
});

function renderHeader(overrides: Partial<React.ComponentProps<typeof DashboardHeader>> = {}) {
  const teams = [createTeam()];
  return render(
    <DashboardHeader
      title="Squad"
      currentDate="Tuesday, 1 July 2031"
      currentDateShort="1 July 2031"
      hasProfileHistory={false}
      hasMatchToday={false}
      isAdvancing={false}
      isUnemployed={false}
      isSaving={false}
      matchMode="live"
      players={[]}
      modeMeta={createModeMeta()}
      onBack={vi.fn()}
      onContinue={vi.fn()}
      onSave={vi.fn()}
      onSelectMatchMode={vi.fn()}
      onSelectSearchPlayer={vi.fn()}
      onSelectSearchTeam={vi.fn()}
      onSkipToMatchDay={vi.fn()}
      onToggleContinueMenu={vi.fn()}
      saveFlash={false}
      seasonComplete={false}
      showContinueMenu={false}
      teams={teams}
      {...overrides}
    />,
  );
}

describe("DashboardHeader between jobs", () => {
  /**
   * Given a manager without a club
   * When the season ends
   * Then Continue is disabled and no match day shortcut is available.
   */
  it("stops a manager between jobs from continuing past season end", () => {
    const onContinue = vi.fn();
    renderHeader({ isUnemployed: true, seasonComplete: true, showContinueMenu: true, onContinue });

    const button = screen.getByRole("button", { name: "Season Complete" });
    expect(button).toBeDisabled();
    fireEvent.click(button);
    expect(onContinue).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Choose match mode" })).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /continueMenu\.skipToMatchDay/ }),
    ).not.toBeInTheDocument();
  });

  /**
   * Given a manager without a club during the season
   * When the manager clicks Continue
   * Then the header requests the next day.
   */
  it("lets a manager between jobs continue during the season", () => {
    const onContinue = vi.fn();
    renderHeader({ isUnemployed: true, onContinue });

    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    expect(onContinue).toHaveBeenCalledOnce();
  });
});

describe("DashboardHeader search", () => {
  /**
   * Given a narrow header whose search field was opened from its button, with a result showing
   * When a keyboard player moves the focus from the field into the results and presses Enter
   * Then the field stays open while the focus is in the results, and Enter picks the player.
   */
  /**
   * Given a team result and a player result. The real Enter key needs user-event, which isn't a
   * dependency here; jsdom doesn't turn a keydown into a click on its own. So this pins what makes
   * Enter and Space work: each result is a native button (whose activation the HTML spec defines
   * as a click), it is named, and it takes the focus.
   */
  it.each([
    ["team", /^Alpha FC/, "onSelectSearchTeam", "team-1"],
    ["player", /Alan Striker/, "onSelectSearchPlayer", "player-1"],
  ] as const)(
    "keeps the results open while the focus moves into a %s result, and picks it",
    (_kind, name, handler, id) => {
      vi.useFakeTimers();
      try {
        const handlers = { onSelectSearchTeam: vi.fn(), onSelectSearchPlayer: vi.fn() };
        renderHeader({
          players: [createPlayer({ full_name: "Alan Striker", match_name: "A. Striker" })],
          ...handlers,
        });
        fireEvent.click(screen.getByRole("button", { name: "common.search" }));
        typeInSearch("al");
        const field = screen.getByRole("textbox", { name: "common.search" });
        const result = screen.getByRole("button", { name });

        fireEvent.blur(field, { relatedTarget: result });
        result.focus();
        act(() => vi.advanceTimersByTime(1000));

        expect(result).toHaveFocus();
        expect(result.tagName).toBe("BUTTON");
        expect(field.closest("[data-search-field]")).not.toHaveClass("hidden");
        expect(screen.getByRole("button", { name })).toBeInTheDocument();
        fireEvent.click(result);
        expect(handlers[handler]).toHaveBeenCalledWith(id);
        const other =
          handler === "onSelectSearchTeam" ? "onSelectSearchPlayer" : "onSelectSearchTeam";
        expect(handlers[other]).not.toHaveBeenCalled();
      } finally {
        vi.useRealTimers();
      }
    },
  );

  /**
   * Given the results showing
   * When the mouse presses a result
   * Then the press doesn't take the focus from the field (WebKit doesn't focus a pressed button,
   * so the field would blur and the results vanish before the click lands).
   */
  it("keeps the focus in the field when a result is pressed with the mouse", () => {
    renderHeader({ players: [createPlayer()] });
    typeInSearch("jo");
    const result = screen.getByRole("button", { name: /John Striker/ });

    expect(fireEvent.mouseDown(result)).toBe(false);
  });

  /**
   * Given the search field opened from its button
   * When the focus leaves the search for something else
   * Then the field folds back to its button and the results close.
   */
  it("folds the field when the focus leaves the search", () => {
    renderHeader({ players: [createPlayer()] });
    fireEvent.click(screen.getByRole("button", { name: "common.search" }));
    const field = screen.getByRole("textbox", { name: "common.search" });

    fireEvent.blur(field, { relatedTarget: null });

    expect(field.closest("[data-search-field]")).toHaveClass("hidden");
  });

  /**
   * Given results showing for a typed name
   * When the field loses the focus to nothing (the window, the bare page)
   * Then the results stay for 200 ms, so a click that is already on its way still lands, and then
   *      close.
   */
  it("closes the results 200 ms after the focus leaves", () => {
    vi.useFakeTimers();
    try {
      renderHeader({ players: [createPlayer()] });
      typeInSearch("jo");
      const field = screen.getByRole("textbox", { name: "common.search" });
      expect(screen.getByRole("button", { name: /John Striker/ })).toBeInTheDocument();

      fireEvent.blur(field, { relatedTarget: null });
      act(() => vi.advanceTimersByTime(199));
      expect(screen.getByRole("button", { name: /John Striker/ })).toBeInTheDocument();
      act(() => vi.advanceTimersByTime(1));
      expect(screen.queryByRole("button", { name: /John Striker/ })).toBeNull();

      fireEvent.focus(field);
      expect(screen.getByRole("button", { name: /John Striker/ })).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  /**
   * Given results showing for a typed name, a player and a team among them
   * When the player picks one of them
   * Then the pick is handed up, the box is emptied, and the results are gone.
   */
  it.each([
    ["player", /John Striker/, "onSelectSearchPlayer", "player-1"],
    ["team", /^Alpha FC/, "onSelectSearchTeam", "team-1"],
  ] as const)("hands up a %s pick and empties the box", (_kind, name, handler, id) => {
    const handlers = { onSelectSearchPlayer: vi.fn(), onSelectSearchTeam: vi.fn() };
    renderHeader({
      players: [createPlayer()],
      teams: [createTeam({ name: "Alpha FC", short_name: "JOH" })],
      ...handlers,
    });
    typeInSearch("jo");
    const field = screen.getByRole("textbox", { name: "common.search" }) as HTMLInputElement;

    fireEvent.click(screen.getByRole("button", { name }));

    expect(handlers[handler]).toHaveBeenCalledWith(id);
    expect(field.value).toBe("");
    expect(screen.queryByRole("button", { name })).toBeNull();
  });
});

describe("DashboardHeader in a narrow window (layout rule L5)", () => {
  /**
   * Given a header too narrow for the search field (a container query hides it there)
   * When the player presses the search button
   * Then the field opens and takes the focus, so search is one press away at any width.
   */
  it("opens a collapsed search field from its button and focuses it", () => {
    renderHeader();
    const field = screen.getByRole("textbox", { name: "common.search" });
    expect(field.closest("[data-search-field]")).toHaveClass("hidden");

    fireEvent.click(screen.getByRole("button", { name: "common.search" }));
    expect(field.closest("[data-search-field]")).not.toHaveClass("hidden");
    expect(field).toHaveFocus();
  });

  /**
   * Given the date with and without its weekday
   * When the header renders
   * Then the full date shows from 42rem of header width and the short one below it. jsdom can't
   * evaluate a container query, so this pins the breakpoint classes; the page harness's
   * screenshots show the switch.
   */
  it("swaps the full date for the short one below 42rem", () => {
    renderHeader();
    expect(screen.getByText("Tuesday, 1 July 2031")).toHaveClass("hidden", "@2xl/header:inline");
    expect(screen.getByText("1 July 2031")).toHaveClass("@2xl/header:hidden");
    expect(screen.getByText("1 July 2031")).not.toHaveClass("hidden");
  });

  /**
   * Given the Continue menu open, with its match modes and the skip action
   * When a keyboard user moves through it
   * Then every item shows the focus ring.
   */
  it("draws the focus ring on every Continue menu item", () => {
    renderHeader({ showContinueMenu: true });
    const items = ["Live", "Spectator", "Delegate", "continueMenu.skipToMatchDay"].map((name) =>
      screen.getByRole("button", { name: new RegExp(name) }),
    );
    for (const item of items) expect(item).toHaveClass("focus-visible:ring-focus");
  });
});
