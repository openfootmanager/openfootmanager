import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import type { GameStateData, PlayerData, StaffData } from "../../store/gameStore";
import { useSettingsStore } from "../../store/settingsStore";
import { createSeasonContext, createTeam } from "../../test-utils/factories";
import { squadPageFor } from "../squad/SquadTab.testMocks";
import YouthAcademyTab from "./YouthAcademyTab";
import { i18nReady } from "../../i18n";

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "youthAcademy.title") return "Youth Academy";
      if (key === "youthAcademy.playersUnder21") return `${params?.count} youth players`;
      if (key === "youthAcademy.recoveryTitle") return "Build your academy";
      if (key === "youthAcademy.recoveryDescription")
        return "Delegate eligible under-21 players from your senior squad or open scouting to look for more prospects.";
      if (key === "youthAcademy.eligibleSeniorPlayers")
        return `${params?.count} eligible senior players`;
      if (key === "youthAcademy.openScouting") return "Open scouting";
      if (key === "youthAcademy.noEligibleSeniorPlayers")
        return "No eligible under-21 senior players are available right now.";
      if (key === "youthAcademy.youthPlayers") return "Youth Players";
      if (key === "youthAcademy.avgOvr") return "Avg OVR";
      if (key === "youthAcademy.avgPotential") return "Avg Potential";
      if (key === "youthAcademy.highPotential") return "High Potential";
      if (key === "youthAcademy.youthCoach") return "Youth Coach";
      if (key === "youthAcademy.youthProspects") return "Youth Prospects";
      if (key === "youthAcademy.recruitmentWorkflowTitle") return "Youth recruitment workflow";
      if (key === "youthAcademy.recruitmentWorkflowHint")
        return "Start, cancel, or reassign academy searches without leaving the Youth Academy view.";
      if (key === "youthAcademy.noYouthPlayers") return "No youth players";
      if (key === "youthAcademy.delegateToYouthAcademy") return "Delegate to youth academy";
      if (key === "youthAcademy.promoteToSeniorSquad") return "Promote to senior squad";
      if (key === "youthAcademy.player") return "Player";
      if (key === "youthAcademy.pos") return "Pos";
      if (key === "youthAcademy.age") return "Age";
      if (key === "youthAcademy.ovr") return "OVR";
      if (key === "youthAcademy.potential") return "Potential";
      if (key === "youthAcademy.growth") return "Growth";
      if (key === "youthAcademy.traits") return "Traits";
      if (key === "youthAcademy.condition") return "Condition";
      if (key.startsWith("youthAcademy.pot")) return key.replace("youthAcademy.", "");
      if (key.startsWith("common.ratingTier.")) return key.replace("common.ratingTier.", "");
      if (key.startsWith("common.posAbbr.")) return key.replace("common.posAbbr.", "");
      if (key === "scouting.youthRecruitment") return "Youth Recruitment";
      if (key === "scouting.youthRecruitmentHint")
        return "Use a scout to search for academy prospects.";
      if (key === "scouting.startYouthSearch") return "Start youth search";
      if (key === "scouting.activeYouthSearches") return `${params?.count} active youth searches`;
      if (key === "scouting.noYouthSearches") return "No youth searches running";
      if (key === "scouting.noScoutsFree") return "No scouts free";
      if (key === "scouting.youthProspectSearch") return "Youth prospect search";
      if (key === "scouting.youthSearchScoutLabel") return "Scout";
      if (key === "scouting.youthSearchRegionLabel") return "Region";
      if (key === "scouting.youthSearchObjectiveLabel") return "Objective";
      if (key === "scouting.selectScout") return "Select scout";
      if (key === "scouting.regionDomestic") return "Domestic";
      if (key === "scouting.regionInternational") return "International";
      if (key === "scouting.objectiveBalanced") return "Balanced";
      if (key === "scouting.objectiveHighPotential") return "High potential";
      if (key === "scouting.objectiveReadySoon") return "Ready soon";
      if (key === "scouting.cancelSearch") return "Cancel";
      if (key === "scouting.reassignSearch") return "Reassign";
      if (key === "scouting.noAlternateScout") return "No alternate scout";
      if (key === "scouting.scoutLabel") return params?.name ? `Scout ${params.name}` : "Scout";
      if (key === "scouting.youthTargetLabel") return "Youth target";
      if (key === "scouting.youthAnyPosition") return "Any position";
      if (key === "scouting.daysLeft") return `${params?.days} days left`;
      if (key === "common.positions.Defender") return "Defender";
      if (key === "common.positions.Midfielder") return "Midfielder";
      if (key === "common.positions.Forward") return "Forward";
      return key;
    },
    i18n: { language: "en" },
  }),
  initReactI18next: { type: "3rdParty", init: () => undefined },
}));

// One element per trait, carrying the label key the real badge prints, so a test can tell which
// traits a row was handed.
vi.mock("../TraitBadge", () => ({
  TraitList: ({ traits }: { traits: string[] }) => (
    <span>
      {traits.map((trait) => (
        <span key={trait}>{`traits.${trait}.label`}</span>
      ))}
    </span>
  ),
}));

const mockedInvoke = vi.mocked(invoke);

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-1",
    match_name: "J. Smith",
    full_name: "John Smith",
    date_of_birth: "2008-01-01",
    nationality: "GB",
    position: "Forward",
    natural_position: "Forward",
    alternate_positions: [],
    training_focus: null,
    attributes: {
      pace: 65,
      stamina: 65,
      strength: 65,
      agility: 65,
      passing: 65,
      shooting: 65,
      tackling: 40,
      dribbling: 65,
      defending: 40,
      positioning: 60,
      vision: 60,
      decisions: 60,
      composure: 60,
      aggression: 50,
      teamwork: 60,
      leadership: 45,
      handling: 20,
      reflexes: 20,
      aerial: 55,
    },
    condition: 80,
    morale: 75,
    injury: null,
    team_id: "team-1",
    retired: false,
    contract_end: "2027-06-30",
    wage: 12000,
    market_value: 350000,
    // The squad projection's verdict for a player born in 2008.
    youth_age_eligible: true,
    stats: {
      appearances: 0,
      goals: 0,
      assists: 0,
      clean_sheets: 0,
      yellow_cards: 0,
      red_cards: 0,
      avg_rating: 0,
      minutes_played: 0,
    },
    career: [],
    transfer_listed: false,
    loan_listed: false,
    transfer_offers: [],
    traits: [],
    ...overrides,
  };
}

function createGameState(players: PlayerData[]): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2026-08-10T00:00:00Z",
      start_date: "2026-07-01T00:00:00Z",
    },
    manager: {
      display_name: "Jane Doe",
      id: "manager-1",
      first_name: "Jane",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team-1",
      career_stats: {
        matches_managed: 0,
        wins: 0,
        draws: 0,
        losses: 0,
        trophies: 0,
        best_finish: null,
      },
      career_history: [],
    },
    teams: [createTeam()],
    players,
    staff: [],
    messages: [],
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

function createScout(overrides: Partial<StaffData> = {}): StaffData {
  return {
    id: "staff-1",
    first_name: "Sam",
    last_name: "Scout",
    display_name: "Sam Scout",
    date_of_birth: "1985-01-01",
    nationality: "GB",
    role: "Scout",
    attributes: {
      coaching: 20,
      judgingAbility: 65,
      judgingPotential: 70,
      physiotherapy: 10,
    },
    team_id: "team-1",
    specialization: null,
    wage: 1000,
    contract_end: "2027-06-30",
    ...overrides,
  };
}

function makeEmptyStaffSlice() {
  return {
    team_staff: [],
    available_staff: [],
    scouting_assignments: [],
    youth_scouting_assignments: [],
  };
}

describe("YouthAcademyTab", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
  });

  function renderEligibleSenior() {
    const player = createPlayer({
      id: "player-young-senior",
      full_name: "Senior Prospect",
      date_of_birth: "2008-01-01",
    });
    const state = createGameState([player]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });

    const onSelectPlayer = vi.fn();
    render(<YouthAcademyTab gameState={state} onSelectPlayer={onSelectPlayer} />);
    return onSelectPlayer;
  }

  /** Given an eligible senior, when Tab reaches his name, then focus is visible and Enter opens his profile. */
  it("shows keyboard focus on an eligible senior and opens the player", async () => {
    const user = userEvent.setup();
    const onSelectPlayer = renderEligibleSenior();
    const button = await screen.findByRole("button", { name: "Senior Prospect" });

    await user.tab();
    expect(button).toHaveFocus();
    expect(button).toHaveClass(
      "focus-visible:ring-2",
      "focus-visible:ring-focus",
      "focus-visible:ring-offset-sunken",
    );
    await user.keyboard("{Enter}");
    expect(onSelectPlayer).toHaveBeenCalledWith("player-young-senior");
  });

  it("renders the empty state when the squad has no youth players", async () => {
    renderEligibleSenior();

    await waitFor(() => {
      expect(screen.getByText("No youth players")).toBeInTheDocument();
    });
    expect(screen.getByText("Build your academy")).toBeInTheDocument();
    expect(screen.getByText("1 eligible senior players")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delegate to youth academy" })).toBeInTheDocument();
  });

  /**
   * Given a senior born in 2008 whom the backend's squad says is too old for the academy
   * When the youth academy opens
   * Then he is not offered: the age rule is the backend's, not one worked out from his birth date.
   */
  it("does not offer a senior the backend says is too old", async () => {
    const player = createPlayer({
      id: "player-young-senior",
      full_name: "Senior Prospect",
      youth_age_eligible: false,
    });
    const state = createGameState([player]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players;
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });

    render(<YouthAcademyTab gameState={state} onSelectPlayer={vi.fn()} />);

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("get_squad", { teamId: "team-1" });
    });
    expect(
      await screen.findByText("No eligible under-21 senior players are available right now."),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Delegate to youth academy" }),
    ).not.toBeInTheDocument();
  });

  /**
   * Given a squad the backend has not answered for yet
   * When the youth academy opens
   * Then it does not claim there is nobody to delegate.
   */
  it("claims nothing about eligible seniors before the squad has answered", async () => {
    const state = createGameState([createPlayer({ youth_age_eligible: undefined })]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return new Promise(() => undefined);
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });

    render(<YouthAcademyTab gameState={state} onSelectPlayer={vi.fn()} />);

    expect(await screen.findByText("Build your academy")).toBeInTheDocument();
    expect(
      screen.queryByText("No eligible under-21 senior players are available right now."),
    ).not.toBeInTheDocument();
  });

  it("delegates eligible senior players from the recovery card", async () => {
    const player = createPlayer({
      id: "player-young-senior",
      full_name: "Senior Prospect",
      date_of_birth: "2008-01-01",
    });
    const gameState = createGameState([player]);
    const updatedGameState = {
      ...gameState,
      players: gameState.players.map((p) =>
        p.id === "player-young-senior" ? { ...p, squad_role: "Youth" as const } : p,
      ),
    };
    const onGameUpdate = vi.fn();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return gameState.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return updatedGameState;
    });

    render(
      <YouthAcademyTab
        gameState={gameState}
        onGameUpdate={onGameUpdate}
        onSelectPlayer={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Delegate to youth academy" })).toBeInTheDocument();
    });
    fireEvent.click(screen.getByRole("button", { name: "Delegate to youth academy" }));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("set_player_squad_role", {
        careerToken: 0,
        playerId: "player-young-senior",
        squadRole: "Youth",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedGameState);
    });
    // The delegated player moves to the prospects table immediately, without
    // waiting for a squad refetch (issue #250).
    await waitFor(() => {
      expect(
        screen.getByText("No eligible under-21 senior players are available right now."),
      ).toBeInTheDocument();
    });
    expect(screen.getByText("Senior Prospect").closest("tr")).not.toBeNull();
  });

  it("opens the scouting tab from the recovery card", async () => {
    const player = createPlayer({
      id: "player-young-senior",
      full_name: "Senior Prospect",
      date_of_birth: "2008-01-01",
    });
    const state = createGameState([player]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });
    const onNavigate = vi.fn();

    render(<YouthAcademyTab gameState={state} onNavigate={onNavigate} onSelectPlayer={vi.fn()} />);

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Open scouting" })).toBeInTheDocument();
    });
    fireEvent.click(screen.getByRole("button", { name: "Open scouting" }));

    expect(onNavigate).toHaveBeenCalledWith("Scouting");
  });

  it("starts youth recruitment directly from the youth academy view", async () => {
    const scout = createScout();
    const youthPlayer = createPlayer({
      id: "player-young",
      full_name: "Rising Star",
      date_of_birth: "2008-01-01",
      squad_role: "Youth",
    });
    const baseState = createGameState([youthPlayer]);
    const gameState = { ...baseState, staff: [scout] };
    const onGameUpdate = vi.fn();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return gameState.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff")
        return {
          team_staff: [scout],
          available_staff: [],
          scouting_assignments: [],
          youth_scouting_assignments: [],
        };
      return gameState;
    });

    render(
      <YouthAcademyTab
        gameState={gameState}
        onGameUpdate={onGameUpdate}
        onSelectPlayer={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByRole("combobox", { name: "Youth target" })).toBeInTheDocument();
    });
    fireEvent.click(screen.getByRole("combobox", { name: "Youth target" }));
    fireEvent.click(screen.getByRole("option", { name: "Defender" }));
    fireEvent.click(screen.getByRole("button", { name: "Start youth search" }));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("start_youth_scouting", {
        careerToken: 0,
        scoutId: "staff-1",
        region: "Domestic",
        objective: "Balanced",
        targetPosition: "Defender",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(gameState);
    });
  });

  /**
   * Given the backend refuses a youth search because a matching one is already active
   * When the manager starts it
   * Then the banner reads the sentence, not the raw translation key.
   */
  it("shows a refused youth search as a sentence, not a key", async () => {
    await i18nReady;
    const scout = createScout();
    const gameState = {
      ...createGameState([
        createPlayer({ id: "p", squad_role: "Youth", date_of_birth: "2008-01-01" }),
      ]),
      staff: [scout],
    };
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return gameState.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff")
        return {
          team_staff: [scout],
          available_staff: [],
          scouting_assignments: [],
          youth_scouting_assignments: [],
        };
      if (command === "start_youth_scouting") {
        throw "be.error.scouting.youthSearchAlreadyActive";
      }
      return gameState;
    });

    render(
      <YouthAcademyTab gameState={gameState} onGameUpdate={vi.fn()} onSelectPlayer={vi.fn()} />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Start youth search" }));

    expect(
      await screen.findByText("A matching youth recruitment search is already active"),
    ).toBeInTheDocument();
    expect(screen.queryByText(/be\.error\./)).not.toBeInTheDocument();
  });

  it("shows youth prospects only and routes row selection", async () => {
    const youthPlayer = createPlayer({
      id: "player-young",
      full_name: "Rising Star",
      date_of_birth: "2008-01-01",
      squad_role: "Youth",
    });
    const seniorPlayer = createPlayer({
      id: "player-older",
      full_name: "Senior Pro",
      date_of_birth: "1998-01-01",
      youth_age_eligible: false,
    });
    const state = createGameState([youthPlayer, seniorPlayer]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });
    const onSelectPlayer = vi.fn();

    render(<YouthAcademyTab gameState={state} onSelectPlayer={onSelectPlayer} />);

    await waitFor(() => {
      expect(screen.getByText("Rising Star")).toBeInTheDocument();
    });
    expect(screen.queryByText("Senior Pro")).not.toBeInTheDocument();

    fireEvent.click(screen.getByText("Rising Star"));

    expect(onSelectPlayer).toHaveBeenCalledWith("player-young");
  });

  /**
   * Given a youth prospect in the academy's list
   * When his actions menu is opened from its button and closed with Escape
   * Then the button says so through aria-expanded, open and then closed again.
   */
  it("says on a prospect's actions button whether his menu is open", async () => {
    const youthPlayer = createPlayer({
      id: "player-young",
      full_name: "Rising Star",
      date_of_birth: "2008-01-01",
      squad_role: "Youth",
    });
    const state = createGameState([youthPlayer]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });

    render(<YouthAcademyTab gameState={state} onSelectPlayer={vi.fn()} />);
    const button = await screen.findByRole("button", { name: "common.playerActions" });
    expect(button).toHaveAttribute("aria-expanded", "false");

    fireEvent.click(button);
    expect(await screen.findByRole("menu")).toBeInTheDocument();
    expect(button).toHaveAttribute("aria-expanded", "true");

    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    expect(button).toHaveAttribute("aria-expanded", "false");
  });

  /**
   * Given two seniors the backend says may join the academy, aged 20 and 18 against their birth dates
   * When the academy opens
   * Then the younger is offered first, each with the age that was sent
   */
  it("offers the seniors youngest first by the age the backend sends", async () => {
    const senior = (name: string, age: number, date_of_birth: string) =>
      createPlayer({
        id: name,
        full_name: name,
        age,
        date_of_birth,
        squad_role: "Senior",
        youth_age_eligible: true,
      });
    const state = createGameState([
      senior("Twenty", 20, "2009-01-01"),
      senior("Eighteen", 18, "2006-01-01"),
    ]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players;
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });

    render(<YouthAcademyTab gameState={state} onSelectPlayer={vi.fn()} />);

    const offered = await screen.findAllByText(/Age (18|20)$/);
    expect(offered.map((line) => line.textContent?.match(/\d+$/)?.[0])).toEqual(["18", "20"]);
  });

  // Regression (issue #250): the prospects list is rendered from the cached
  // get_squad fetch, which only refreshes on remount or when the game clock
  // advances. Promoting a player must patch that cache from the mutation
  // response, or the promoted player lingers in the list until the user
  // switches pages.
  /**
   * Given youth prospects rated 50 whose ceilings are 81 (S) and 77 (A)
   * When the academy lists them
   * Then no ceiling shows: no number, tier letter or growth bar in the table, and no average
   *      potential or high-potential count above it. Potential is only ever an opinion, on the
   *      player's profile (maintainer, 21 Oct).
   */
  it("never shows a prospect's potential", async () => {
    const prospect = (id: string, potential: number) =>
      createPlayer({
        id,
        full_name: `Prospect ${id}`,
        date_of_birth: "2008-01-01",
        squad_role: "Youth",
        potential,
        ovr: 50,
      });
    const state = createGameState([prospect("s", 81), prospect("a", 77)]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });

    render(<YouthAcademyTab gameState={state} />);

    const row = within(await screen.findByRole("row", { name: /Prospect s\b/ }));
    expect(row.queryByText("81")).not.toBeInTheDocument();
    expect(row.queryByText("S")).not.toBeInTheDocument();
    expect(screen.queryByText("77")).not.toBeInTheDocument();
    expect(screen.queryByRole("columnheader", { name: "Potential" })).not.toBeInTheDocument();
    expect(screen.queryByRole("columnheader", { name: "Growth" })).not.toBeInTheDocument();
    expect(screen.queryByText("Avg Potential")).not.toBeInTheDocument();
    expect(screen.queryByText("High Potential")).not.toBeInTheDocument();
  });

  /**
   * Given a prospect whom the old rule tagged a wonderkid, beside an attribute trait
   * When the academy lists him
   * Then his row shows the attribute trait and no Wonderkid chip: a list never carries it
   *      (maintainer, 1 Nov)
   */
  it("shows no Wonderkid chip in the academy", async () => {
    const state = createGameState([
      createPlayer({
        id: "kid",
        full_name: "Prospect kid",
        date_of_birth: "2008-01-01",
        squad_role: "Youth",
        traits: ["Wonderkid", "Speedster"],
      }),
    ]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });

    render(<YouthAcademyTab gameState={state} />);

    const row = within(await screen.findByRole("row", { name: /Prospect kid\b/ }));
    expect(row.getByText("traits.Speedster.label")).toBeInTheDocument();
    expect(row.queryByText("traits.Wonderkid.label")).not.toBeInTheDocument();
  });

  /**
   * Given prospects rated 55, 62 and 48, whose ceilings run the other way
   * When the academy lists them
   * Then they come best-rated first (62, 55, 48): the order no longer tells their ceilings
   */
  it("lists prospects best-rated first", async () => {
    const prospect = (id: string, ovr: number, potential: number) =>
      createPlayer({
        id,
        full_name: `Prospect ${id}`,
        date_of_birth: "2008-01-01",
        squad_role: "Youth",
        potential,
        ovr,
      });
    const state = createGameState([
      prospect("mid", 55, 70),
      prospect("top", 62, 66),
      prospect("low", 48, 90),
    ]);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return state;
    });

    render(<YouthAcademyTab gameState={state} />);

    await screen.findByRole("row", { name: /Prospect top\b/ });
    const rows = screen.getAllByRole("row");
    const rowOf = (id: string) =>
      rows.findIndex((row) => row.textContent?.includes(`Prospect ${id}`) ?? false);
    expect(rowOf("top")).toBeGreaterThan(-1);
    expect(rowOf("top")).toBeLessThan(rowOf("mid"));
    expect(rowOf("mid")).toBeLessThan(rowOf("low"));
  });

  it("removes a promoted player from the prospects list without a refetch", async () => {
    const youthPlayer = createPlayer({
      id: "player-young",
      full_name: "Rising Star",
      date_of_birth: "2008-01-01",
      squad_role: "Youth",
    });
    const gameState = createGameState([youthPlayer]);
    const updatedGameState = {
      ...gameState,
      players: gameState.players.map((p) =>
        p.id === "player-young" ? { ...p, squad_role: "Senior" as const } : p,
      ),
    };
    mockedInvoke.mockImplementation(async (command: string) => {
      // get_squad keeps serving the pre-promotion roster: no refetch happens
      // while the tab stays mounted, so the component must apply the
      // set_player_squad_role response itself.
      if (command === "get_squad") return gameState.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return updatedGameState;
    });

    render(
      <YouthAcademyTab gameState={gameState} onGameUpdate={vi.fn()} onSelectPlayer={vi.fn()} />,
    );

    await waitFor(() => {
      expect(screen.getByText("Rising Star")).toBeInTheDocument();
    });
    fireEvent.contextMenu(screen.getByText("Rising Star").closest("tr") as HTMLTableRowElement);
    fireEvent.click(screen.getByRole("menuitem", { name: "Promote to senior squad" }));

    await waitFor(() => {
      expect(screen.getByText("No youth players")).toBeInTheDocument();
    });
    // The promoted 18-year-old leaves the prospects table (no <tr> ancestor)
    // and reappears in the recovery card as an eligible under-21 senior.
    expect(screen.getByText("Rising Star").closest("tr")).toBeNull();
  });

  /**
   * Given a youngster on the shortlist
   * When he is signed from the academy
   * Then he leaves the shortlist for the academy's own, without a refetch.
   */
  it("moves a shortlisted youngster among the academy players once signed", async () => {
    const found = createPlayer({ id: "found", full_name: "New Star", team_id: null });
    const action = {
      id: "prospect:found",
      label: "New Star",
      action_type: { ChooseOption: { options: [] } },
      resolved: false,
    };
    const message = {
      id: "youth-shortlist-1",
      sender: "Ann",
      date: "2026-08-01",
      actions: [action],
    };
    const gameState = {
      ...createGameState([]),
      messages: [{ ...message, context: { youth_prospects: [found] } }],
    } as unknown as GameStateData;
    const signed = createPlayer({
      id: "found",
      full_name: "New Star",
      date_of_birth: "2010-01-01",
      squad_role: "Youth",
    });
    const updated = { ...gameState, players: [signed], messages: [] };
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "get_squad") return [];
      if (command === "get_staff") return makeEmptyStaffSlice();
      if (command === "get_youth_prospect_opinions") return {};
      if (command === "resolve_message_action") return { game: updated };
      return squadPageFor(command, args, [signed]);
    });
    const tab = (game: GameStateData) => (
      <YouthAcademyTab gameState={game} onGameUpdate={onGameUpdate} onSelectPlayer={vi.fn()} />
    );
    const onGameUpdate = vi.fn((game: GameStateData) => rerender(tab(game)));
    const { rerender } = render(tab(gameState));

    const shortlist = () => screen.queryByRole("table", { name: "youthAcademy.shortlistTitle" });
    expect(shortlist()).toHaveTextContent("New Star");
    fireEvent.click(screen.getByRole("button", { name: /option\.sign\.label: New Star/ }));

    await waitFor(() => expect(onGameUpdate).toHaveBeenCalledWith(updated));
    await waitFor(() => expect(screen.getByText("New Star")).toBeInTheDocument());
    expect(screen.queryByRole("button", { name: /option\.sign\.label/ })).toBeNull();
  });

  it("promotes youth academy players through the context menu", async () => {
    const youthPlayer = createPlayer({
      id: "player-young",
      full_name: "Rising Star",
      date_of_birth: "2008-01-01",
      squad_role: "Youth",
    });
    const gameState = createGameState([youthPlayer]);
    const updatedGameState = {
      ...gameState,
      players: gameState.players.map((p) =>
        p.id === "player-young" ? { ...p, squad_role: "Senior" as const } : p,
      ),
    };
    const onGameUpdate = vi.fn();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return gameState.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff") return makeEmptyStaffSlice();
      return updatedGameState;
    });

    render(
      <YouthAcademyTab
        gameState={gameState}
        onGameUpdate={onGameUpdate}
        onSelectPlayer={vi.fn()}
      />,
    );

    await waitFor(() => {
      expect(screen.getByText("Rising Star")).toBeInTheDocument();
    });
    const playerRow = screen.getByText("Rising Star").closest("tr");
    expect(playerRow).not.toBeNull();
    fireEvent.contextMenu(playerRow as HTMLTableRowElement);
    fireEvent.click(screen.getByRole("menuitem", { name: "Promote to senior squad" }));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("set_player_squad_role", {
        careerToken: 0,
        playerId: "player-young",
        squadRole: "Senior",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedGameState);
    });
  });

  /**
   * Given a youth coach known as "Cafu" (Marcos Evangelista)
   * When the youth academy is drawn
   * Then the coach badge shows the backend's display name.
   */
  it("names the youth coach by their display name", async () => {
    const coach = createScout({
      id: "staff-coach",
      first_name: "Marcos",
      last_name: "Evangelista",
      display_name: "Cafu",
      role: "Coach",
      specialization: "Youth",
    });
    const state = { ...createGameState([createPlayer({ squad_role: "Youth" })]), staff: [coach] };
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_staff")
        return {
          team_staff: [coach],
          available_staff: [],
          scouting_assignments: [],
          youth_scouting_assignments: [],
        };
      return state;
    });

    render(<YouthAcademyTab gameState={state} onSelectPlayer={vi.fn()} />);

    expect(await screen.findByText(/Cafu \(/)).toBeInTheDocument();
    expect(screen.queryByText(/Marcos Evangelista/)).not.toBeInTheDocument();
  });

  describe("prospects list", () => {
    const prospects = () => [
      createPlayer({ id: "y1", full_name: "Ana Young", match_name: "Ana", squad_role: "Youth" }),
      createPlayer({ id: "y2", full_name: "Ben Young", match_name: "Ben", squad_role: "Youth" }),
    ];

    function open(view: "cards" | "table", onSelectPlayer = vi.fn()) {
      useSettingsStore.setState({
        settings: { ...useSettingsStore.getState().settings, list_view: view },
      });
      const state = createGameState(prospects());
      mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
        if (command === "get_squad") return state.players;
        if (command === "get_staff") return makeEmptyStaffSlice();
        return squadPageFor(command, args, state.players) ?? state;
      });
      render(<YouthAcademyTab gameState={state} onSelectPlayer={onSelectPlayer} />);
    }

    /**
     * Given the prospects as a table
     * When a prospect's name, reachable with Tab, is activated
     * Then that prospect's profile opens once
     */
    it("opens a prospect once from the table's focusable name button", async () => {
      const onSelectPlayer = vi.fn();
      open("table", onSelectPlayer);
      const name = await screen.findByRole("button", { name: "Ben Young" });
      expect(name.tagName).toBe("BUTTON");
      expect(name.tabIndex).toBe(0);
      fireEvent.click(name);
      expect(onSelectPlayer).toHaveBeenCalledExactlyOnceWith("y2");
    });

    /**
     * Given cards as the saved list view
     * When the youth academy opens
     * Then the prospects are cards, not a table, and each card's menu can promote its player.
     */
    it("shows the prospects as cards, with the row's actions on each", async () => {
      open("cards");

      const [firstMenuButton] = await screen.findAllByRole("button", {
        name: "common.playerActions",
      });
      fireEvent.click(firstMenuButton);

      expect(screen.queryByRole("table")).not.toBeInTheDocument();
      expect(screen.getByRole("menuitem", { name: "Promote to senior squad" })).toBeInTheDocument();
    });

    /**
     * Given two prospects
     * When the manager searches for one
     * Then only the player the backend names stays.
     */
    it("keeps the prospects the backend says match the search", async () => {
      open("table");

      fireEvent.change(await screen.findByRole("textbox", { name: "players.searchPlaceholder" }), {
        target: { value: "ben" },
      });

      await waitFor(() => expect(screen.queryByText("Ana Young")).not.toBeInTheDocument());
      expect(screen.getByText("Ben Young")).toBeInTheDocument();
    });

    /**
     * Given two prospects
     * When the search matches neither
     * Then the list says so instead of showing an empty table.
     */
    it("says so when no prospect passes the filters", async () => {
      open("table");

      fireEvent.change(await screen.findByRole("textbox", { name: "players.searchPlaceholder" }), {
        target: { value: "nobody" },
      });

      expect(await screen.findByText("players.noMatch")).toHaveAttribute("role", "status");
      expect(screen.queryByRole("table")).not.toBeInTheDocument();
    });
  });
});
