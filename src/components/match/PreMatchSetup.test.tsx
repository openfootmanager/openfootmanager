import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { describe, expect, it, vi } from "vitest";

import PreMatchSetup from "./PreMatchSetup";
import { ratingTierClass } from "../../lib/ratingTier";
import type { FixtureData, GameStateData, LeagueData } from "../../store/gameStore";
import { useGameStore } from "../../store/gameStore";
import type { MatchSnapshot } from "./types";

// Mock the few external dependencies PreMatchSetup pulls in at render time so we
// can exercise the real component tree (the opponent scout panel in particular).
vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});
vi.mock("../../hooks/useConditionBands", async () => {
  const { cannedConditionBandsModule } = await import("../../test-utils/conditionBands");
  return cannedConditionBandsModule();
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, opts?: unknown) => {
      if (key === "tournaments.competitions.nationalCup") return "Copa Nacional";
      if (typeof opts === "string") return opts;
      if (opts && typeof opts === "object" && "defaultValue" in opts) {
        return (opts as { defaultValue: string }).defaultValue;
      }
      return key;
    },
    i18n: { language: "en" },
  }),
}));
vi.mock("../../context/ThemeContext", () => ({
  useTheme: () => ({ isDark: false, toggleTheme: vi.fn() }),
}));

function enginePlayer(over: Record<string, unknown>): Record<string, unknown> {
  return {
    id: "p",
    name: "Player",
    position: "Midfielder",
    condition: 100,
    pace: 50,
    stamina: 50,
    strength: 50,
    agility: 50,
    passing: 50,
    shooting: 50,
    tackling: 50,
    dribbling: 50,
    defending: 50,
    positioning: 50,
    vision: 50,
    decisions: 50,
    composure: 50,
    aggression: 50,
    teamwork: 50,
    leadership: 50,
    handling: 50,
    reflexes: 50,
    aerial: 50,
    ovr: 60,
    traits: [],
    ...over,
  };
}

const homePlayers = [
  enginePlayer({ id: "h-gk", name: "Home GK", position: "Goalkeeper" }),
  enginePlayer({ id: "h-df", name: "Home Def", position: "Defender" }),
  enginePlayer({ id: "h-mf", name: "Home Mid", position: "Midfielder" }),
  enginePlayer({ id: "h-fw", name: "Home Fwd", position: "Forward" }),
];
const awayPlayers = [
  enginePlayer({ id: "a-gk", name: "Away GK", position: "Goalkeeper" }),
  enginePlayer({ id: "a-fw", name: "Away Fwd", position: "Forward" }),
];

const emptySetPieces = {
  free_kick_taker: null,
  corner_taker: null,
  penalty_taker: null,
  captain: null,
};

function snapshot(awayRoster: Record<string, unknown>[] = awayPlayers): Record<string, unknown> {
  return {
    home_team: {
      id: "home1",
      name: "Home FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: homePlayers,
    },
    away_team: {
      id: "away1",
      name: "Away FC",
      formation: "4-3-3", // distinct from home, so it only appears in the opponent panel
      play_style: "Counter",
      players: awayRoster,
    },
    home_bench: [],
    away_bench: [],
    home_set_pieces: emptySetPieces,
    away_set_pieces: emptySetPieces,
  };
}

function gameState(): Record<string, unknown> {
  return {
    clock: { current_date: "2026-08-01" },
    players: [],
    teams: [
      {
        id: "home1",
        name: "Home FC",
        short_name: "HOM",
        colors: { primary: "#10b981", secondary: "#1a3a6b" },
      },
      {
        id: "away1",
        name: "Away FC",
        short_name: "AWY",
        colors: { primary: "#6366f1", secondary: "#1a3a6b" },
      },
    ],
  };
}

function renderSetup(
  currentFixture?: FixtureData,
  competitions?: LeagueData[],
  awayRoster?: Record<string, unknown>[],
) {
  const state = gameState();
  if (competitions) state.competitions = competitions;
  return render(
    <PreMatchSetup
      // The two fixtures build partial objects deliberately — this test exercises the setup
      // screen, not the full match snapshot — so the cast is the honest spelling of "stands in
      // for". It goes through `unknown` because the shapes genuinely do not overlap, and the
      // two `eslint-disable` lines it used to carry were decorative: there is no ESLint here.
      snapshot={snapshot(awayRoster) as unknown as MatchSnapshot}
      gameState={state as unknown as GameStateData}
      currentFixture={currentFixture}
      userSide="Home"
      onStart={vi.fn()}
      onUpdateSnapshot={vi.fn()}
    />,
  );
}

describe("PreMatchSetup opponent scout panel", () => {
  /** Given a pre-match token, when its player name is hovered,
   * then its summary appears outside the clipped pitch. */
  it("shows a pre-match token summary when its name is hovered", () => {
    renderSetup();
    const control = screen.getByRole("button", { name: "Home GK" });
    fireEvent.mouseEnter(within(control).getByText("HOME GK"));
    const tooltip = screen.getByRole("tooltip");
    expect(tooltip).toHaveTextContent("squad.pitchTokenTooltip");
    expect(control).not.toContainElement(tooltip);
  });

  /** Given a pre-match token, when its player control receives keyboard focus,
   * then its summary is visible and described without replacing the player's name. */
  it("keeps the pre-match player name while describing its focused token", () => {
    renderSetup();
    const control = screen.getByRole("button", { name: "Home GK" });
    act(() => control.focus());
    expect(control).toHaveFocus();
    expect(control).toHaveAccessibleName("Home GK");
    expect(control).toHaveAccessibleDescription("squad.pitchTokenTooltip");
    expect(screen.getByRole("tooltip")).toHaveTextContent("squad.pitchTokenTooltip");
    expect(screen.getByRole("tooltip")).toHaveAttribute(
      "id",
      control.getAttribute("aria-describedby"),
    );
    act(() => control.blur());
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  /** Given a focused player and its visible tooltip, when Escape is pressed,
   * then the tooltip closes while focus and the accessible description remain. */
  it("dismisses the focused player tooltip with Escape without moving focus", () => {
    renderSetup();
    const control = screen.getByRole("button", { name: "Home GK" });
    act(() => control.focus());
    expect(screen.getByRole("tooltip")).toBeInTheDocument();
    fireEvent.keyDown(control, { key: "Escape" });
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    expect(control).toHaveFocus();
    expect(control).toHaveAccessibleDescription("squad.pitchTokenTooltip");
  });

  /**
   * Given a home side at 100% condition and an opponent at 30%, which the backend calls fresh and
   * exhausted
   * When each side's pitch is shown
   * Then the bars on its tokens are filled in its band's tone.
   */
  it("fills the pitch tokens' condition bars in the backend's bands", () => {
    renderSetup(undefined, undefined, [
      enginePlayer({ id: "a-t", name: "Away Tired", position: "Forward", condition: 30 }),
    ]);
    const fills = () => screen.getAllByTestId("pitch-token-condition-fill");

    for (const fill of fills()) expect(fill).toHaveClass("bg-tone-good-solid");
    fireEvent.click(screen.getByRole("button", { name: /Away FC/ }));
    for (const fill of fills()) expect(fill).toHaveClass("bg-tone-low-solid");
  });

  it("scouts the opponent squad on the Opponent tab", () => {
    renderSetup();

    // Default "Your Team" view: opponent players are not listed.
    expect(screen.queryByText("Away Fwd")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /Away FC/ }));

    // The opponent scout panel lists the opponent's players by name.
    expect(screen.getByText("Away GK")).toBeTruthy();
    expect(screen.getByText("Away Fwd")).toBeTruthy();
  });

  /**
   * Given an opponent at 72% condition
   * When the manager opens the opponent's scout panel
   * Then the percentage uses the backend's fair tone for the tiring band.
   */
  it("paints an opponent's condition in its backend band", () => {
    renderSetup(undefined, undefined, [
      enginePlayer({ id: "a-t", name: "Away Tired", position: "Forward", condition: 72 }),
    ]);

    fireEvent.click(screen.getByRole("button", { name: /Away FC/ }));

    expect(screen.getByText("72%")).toHaveClass("text-tone-fair");
  });

  /**
   * Given opponent players rated 76 and 77 (and key stats of 76 and 77), either side of the A-tier
   *       cut-off
   * When the opponent scout panel lists them
   * Then each rating and key stat takes the colour of its backend tier (B and A).
   */
  it("colours the opponent's ratings and key stats by their backend tier", () => {
    renderSetup(undefined, undefined, [
      enginePlayer({ id: "a-b", name: "Away B", position: "Forward", ovr: 76, shooting: 76 }),
      enginePlayer({ id: "a-a", name: "Away A", position: "Forward", ovr: 77, shooting: 77 }),
    ]);

    fireEvent.click(screen.getByRole("button", { name: /Away FC/ }));

    const statsOf = (name: string, rating: string) =>
      within(screen.getByText(name).closest("div.flex") as HTMLElement)
        .getAllByText(rating)
        .filter((element) => element.className.includes("tabular-nums"));
    // The rating and the shooting stat of each player: an empty list must not pass the loops below.
    const aTier = statsOf("Away A", "77");
    const bTier = statsOf("Away B", "76");
    expect(aTier.length).toBeGreaterThanOrEqual(2);
    expect(bTier.length).toBeGreaterThanOrEqual(2);
    for (const element of aTier) {
      expect(element).toHaveClass(...ratingTierClass("A", "text").split(" "));
    }
    for (const element of bTier) {
      expect(element).toHaveClass(...ratingTierClass("B", "text").split(" "));
    }
  });

  it("shows the translated competition name for the current named cup fixture", () => {
    const fixture: FixtureData = {
      competitive: true,
      advancing_team_id: null,
      id: "cup-match",
      competition_id: "cup-2026",
      competition: "Cup",
      matchday: 1,
      date: "2026-08-01",
      home_team_id: "home1",
      away_team_id: "away1",
      status: "Scheduled",
      result: null,
    };
    renderSetup(fixture, [
      {
        id: "cup-2026",
        name: "National Cup",
        name_key: "tournaments.competitions.nationalCup",
        season: 2026,
        fixtures: [fixture],
        standings: [],
      },
    ]);

    expect(screen.getByText("Copa Nacional")).toBeInTheDocument();
  });
});

describe("PreMatchSetup positions", () => {
  const LINES = [
    "Goalkeeper",
    ...Array<string>(4).fill("Defender"),
    ...Array<string>(4).fill("Midfielder"),
    ...Array<string>(2).fill("Forward"),
  ];
  const eleven = (side: string) =>
    LINES.map((position, index) =>
      enginePlayer({ id: `${side}-${index}`, name: `${side} ${index}`, position }),
    );

  /** Both sides in a 4-4-2, where the match has each side's sixth man in a slot somebody moved. */
  function renderWithMovedSlots() {
    const raw = snapshot(eleven("Away")) as {
      home_team: { players: Record<string, unknown>[] };
      away_team: { formation: string };
      [field: string]: unknown;
    };
    raw.home_team.players = eleven("Home");
    raw.away_team.formation = "4-4-2";
    raw.home_slot_positions = { "Home-6": "DefensiveMidfielder" };
    raw.away_slot_positions = { "Away-6": "AttackingMidfielder" };
    render(
      <PreMatchSetup
        snapshot={raw as unknown as MatchSnapshot}
        gameState={gameState() as unknown as GameStateData}
        userSide="Home"
        onStart={vi.fn()}
        onUpdateSnapshot={vi.fn()}
      />,
    );
  }

  /**
   * Given a match that has a centre midfielder in defensive midfield, where his manager moved him
   * When the pre-match pitch is shown
   * Then his token says defensive midfielder and offers that position's roles.
   */
  it("shows a moved slot's position and roles on the manager's pitch", () => {
    renderWithMovedSlots();

    const token = within(screen.getByRole("button", { name: "Home 6" }));
    expect(token.getByText("DM")).toBeInTheDocument();
    expect(token.queryByText("CM")).not.toBeInTheDocument();
    expect(
      within(screen.getByRole("button", { name: "Home 7" })).getByText("CM"),
    ).toBeInTheDocument();

    fireEvent.click(token.getByRole("combobox"));
    expect(screen.getByRole("option", { name: "AnchorMan" })).toBeInTheDocument();
  });

  /**
   * Given the same match, with an opponent in attacking midfield
   * When the opponent's pitch is shown
   * Then it names that position too.
   */
  it("shows the opponent's slots as the match has them", () => {
    renderWithMovedSlots();
    expect(screen.queryByText("AM")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /Away FC/ }));

    expect(screen.getByText("AM")).toBeInTheDocument();
  });
});

describe("PreMatchSetup set pieces", () => {
  /**
   * Given the backend's orders for the eleven: the defender first for corners, the forward for
   *       penalties, and the goalkeeper only in the captain's
   * When the set-piece lists are shown
   * Then each is in the backend's order, and Auto-select gives each job to the first of its list.
   */
  it("lists the takers in the order Auto-select picks from", async () => {
    const mockedInvoke = vi.mocked(invoke);
    mockedInvoke.mockReset();
    useGameStore.setState({
      gameState: {
        career_token: 7,
        manager: { team_id: null },
        players: [],
      } as unknown as GameStateData,
    });
    const ranking = (...ids: string[]) => ids.map((player_id) => ({ player_id, score: 60 }));
    const commands: unknown[] = [];
    mockedInvoke.mockImplementation(async (command, args) => {
      if (command === "apply_match_command") commands.push((args as { command: unknown }).command);
      if (command !== "auto_select_set_pieces") return undefined;
      return {
        captain: "h-gk",
        penalty_taker: "h-fw",
        free_kick_taker: "h-mf",
        corner_taker: "h-df",
        captain_ranking: ranking("h-gk", "h-mf", "h-fw", "h-df"),
        penalty_ranking: ranking("h-fw", "h-df", "h-mf"),
        free_kick_ranking: ranking("h-mf", "h-df", "h-fw"),
        corner_ranking: ranking("h-df", "h-mf", "h-fw"),
      };
    });
    renderSetup();
    await act(async () => {}); // the backend has ranked the eleven

    const namesIn = (label: string) => {
      const list = screen.getByRole("combobox", { name: label });
      fireEvent.click(list);
      const [, ...names] = within(screen.getByRole("listbox"))
        .getAllByRole("option")
        .map((option) => option.textContent);
      fireEvent.click(list);
      return names;
    };
    expect(namesIn("match.captain")).toEqual(["Home GK", "Home Mid", "Home Fwd", "Home Def"]);
    expect(namesIn("match.penaltyTaker")).toEqual(["Home Fwd", "Home Def", "Home Mid"]);
    expect(namesIn("match.freeKickTaker")).toEqual(["Home Mid", "Home Def", "Home Fwd"]);
    expect(namesIn("match.cornerTaker")).toEqual(["Home Def", "Home Mid", "Home Fwd"]);

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "match.autoSelectTakers" }));
    });
    expect(commands).toEqual([
      { SetCaptain: { side: "Home", player_id: "h-gk" } },
      { SetPenaltyTaker: { side: "Home", player_id: "h-fw" } },
      { SetFreeKickTaker: { side: "Home", player_id: "h-mf" } },
      { SetCornerTaker: { side: "Home", player_id: "h-df" } },
    ]);
  });
});

describe("PreMatchSetup auto-select", () => {
  /** Career 7 on screen; the backend answers the best eleven with `answer`. */
  async function pressAutoSelect(answer: () => unknown) {
    const mockedInvoke = vi.mocked(invoke);
    mockedInvoke.mockReset();
    // A manager with no club, so the screen asks for no familiarity grades.
    useGameStore.setState({
      gameState: {
        career_token: 7,
        manager: { team_id: null },
        players: [],
      } as unknown as GameStateData,
    });
    mockedInvoke.mockImplementation(async (command: string) =>
      command === "auto_select_match_eleven" ? answer() : undefined,
    );
    const raw = snapshot();
    // A bench man rated far above everyone: who starts is still not the screen's to say.
    raw.home_bench = [
      enginePlayer({ id: "b-df", name: "Bench Def", position: "Defender", ovr: 90 }),
    ];
    const onUpdateSnapshot = vi.fn();
    render(
      <PreMatchSetup
        snapshot={raw as unknown as MatchSnapshot}
        gameState={gameState() as unknown as GameStateData}
        userSide="Home"
        onStart={vi.fn()}
        onUpdateSnapshot={onUpdateSnapshot}
      />,
    );
    const button = screen.getByRole("button", { name: "match.autoSelectXI" });
    await act(async () => {
      fireEvent.click(button);
    });
    const commands = mockedInvoke.mock.calls.filter(([command]) =>
      ["apply_match_command", "auto_select_match_eleven"].includes(command),
    );
    return { button, commands, onUpdateSnapshot };
  }

  /**
   * Given a match waiting at kick-off, with a better rated defender on the bench
   * When the manager presses Auto-select
   * Then the backend is asked for its eleven once, for this career, no swap is sent, and the match
   *      it answers with is the one shown.
   */
  it("fields the eleven the backend picks", async () => {
    const picked = snapshot();

    const { commands, onUpdateSnapshot } = await pressAutoSelect(() => picked);

    expect(commands).toEqual([["auto_select_match_eleven", { careerToken: 7 }]]);
    expect(onUpdateSnapshot).toHaveBeenCalledExactlyOnceWith(picked);
  });

  /**
   * Given a match that has kicked off in the meantime
   * When the manager presses Auto-select and the backend refuses
   * Then the match shown stays as it was and the button can be pressed again.
   */
  it("keeps the eleven when the backend refuses", async () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});

    const { button, onUpdateSnapshot } = await pressAutoSelect(() => {
      throw new Error("be.error.liveMatch.preMatchSwapTooLate");
    });

    expect(onUpdateSnapshot).not.toHaveBeenCalled();
    expect(button).toBeEnabled();
    logged.mockRestore();
  });
});

/** Given a player on the pitch, when picked for a swap, then his description retains the fit too. */
it("describes and outlines the chosen pre-match token", () => {
  renderSetup();
  const keeper = screen.getByRole("button", { name: "Home GK" });
  fireEvent.click(keeper);
  expect(keeper).toHaveAccessibleDescription(/tactics.selectedPlayer.*squad.pitchTokenTooltip/);
  expect(keeper.firstElementChild).toHaveClass("forced-colors:outline-double");
  fireEvent.click(keeper);
  expect(keeper).toHaveAccessibleDescription("squad.pitchTokenTooltip");
  expect(keeper.firstElementChild).not.toHaveClass("forced-colors:outline-double");
});
