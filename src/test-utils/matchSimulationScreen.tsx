/**
 * What the tests of the match-day screen (`pages/MatchSimulation`) share: stand-ins for the screens
 * it hands the match to, each showing only what the orchestrator gives it and the buttons that
 * call back, and the match and game it is drawn from.
 *
 * A test file mocks a screen with its stand-in:
 * `vi.mock("../components/match/MatchLive", async () => (await import(...)).matchLiveModule())`.
 */

import { defaultTeamTraining } from "./factories";
import { emptyTeamStats } from "./teamStats";

/** A stand-in for the `PreMatchSetup` screen. */
export function preMatchSetupModule() {
  return {
    default: ({
      snapshot,
      onStart,
    }: {
      snapshot: { home_team: { name: string } };
      onStart?: () => void;
    }) => (
      <div data-testid="prematch">
        {snapshot.home_team.name}
        <button type="button" data-testid="prematch-start" onClick={onStart}>
          Start
        </button>
      </div>
    ),
  };
}

/** A stand-in for the `MatchLive` screen. */
export function matchLiveModule() {
  return {
    default: ({
      snapshot,
      userSide,
      isSpectator,
      preferredSpeed,
      onPreferredSpeedChange,
      onSnapshotUpdate,
      onHalfTime,
      onFullTime,
    }: {
      snapshot: { home_team: { name: string } };
      userSide?: string | null;
      isSpectator?: boolean;
      preferredSpeed?: string;
      onPreferredSpeedChange?: (speed: string) => void;
      onSnapshotUpdate?: (snapshot: Record<string, unknown>) => void;
      onHalfTime?: () => void;
      onFullTime?: () => void;
    }) => (
      <div
        data-testid="match-live-container"
        data-preferred-speed={preferredSpeed ?? "normal"}
        data-user-side={userSide ?? "none"}
        data-spectator={String(isSpectator)}
      >
        {snapshot.home_team.name}
        {/* The step that reaches half time: the snapshot says so before the screen is handed over. */}
        <button
          type="button"
          data-testid="match-report-halftime-snapshot"
          onClick={() => onSnapshotUpdate?.({ ...snapshot, phase: "HalfTime" })}
        >
          Reach Half Time
        </button>
        <button type="button" data-testid="match-live" onClick={onFullTime}>
          Full Time
        </button>
        <button type="button" data-testid="match-trigger-halftime" onClick={onHalfTime}>
          Half Time
        </button>
        <button
          type="button"
          data-testid="match-trigger-speed-fast"
          onClick={() => onPreferredSpeedChange?.("fast")}
        >
          Fast
        </button>
      </div>
    ),
  };
}

/** A stand-in for the `HalfTimeBreak` screen. */
export function halfTimeBreakModule() {
  return {
    default: ({
      isSpectator,
      onResume,
      importantEvents,
    }: {
      isSpectator?: boolean;
      onResume?: () => void;
      importantEvents?: { event_type: string }[];
    }) => (
      <div data-testid="halftime" data-spectator={String(isSpectator)}>
        <div data-testid="halftime-important-events">
          {(importantEvents ?? []).map((event) => event.event_type).join(",")}
        </div>
        <button type="button" data-testid="halftime-resume" onClick={onResume}>
          Resume
        </button>
      </div>
    ),
  };
}

/** A stand-in for the `PostMatchScreen` screen. */
export function postMatchScreenModule() {
  return {
    default: ({
      userResult,
      onContinue,
      onFinish,
    }: {
      userResult?: string | null;
      onContinue?: () => void;
      onFinish?: () => void;
    }) => (
      <div>
        <div data-testid="postmatch-result">{userResult ?? "none"}</div>
        <button type="button" data-testid="postmatch-continue" onClick={onContinue}>
          Continue
        </button>
        <button type="button" data-testid="postmatch-finish" onClick={onFinish}>
          Finish Match
        </button>
      </div>
    ),
  };
}

/** A stand-in for the `RoundDigestScreen` screen. */
export function roundDigestScreenModule() {
  return {
    default: ({
      roundSummary,
      currentFixture,
      userResult,
      onPressConference,
      onFinish,
    }: {
      roundSummary?: unknown;
      currentFixture?: { id: string } | null;
      userResult?: string | null;
      onPressConference?: () => void;
      onFinish?: () => void;
    }) => (
      <div>
        <div data-testid="digest-round-summary">
          {roundSummary ? JSON.stringify(roundSummary) : "null"}
        </div>
        <div data-testid="digest-result">{userResult ?? "none"}</div>
        <div data-testid="digest-fixture">{currentFixture?.id ?? "none"}</div>
        <button type="button" data-testid="digest-press" onClick={onPressConference}>
          Press Conference
        </button>
        <button type="button" data-testid="digest-finish" onClick={onFinish}>
          Skip
        </button>
      </div>
    ),
  };
}

/** A stand-in for the `PressConference` screen. */
export function pressConferenceModule() {
  return {
    default: ({ userResult }: { userResult?: string | null }) => (
      <div data-testid="press">{userResult ?? "none"}</div>
    ),
  };
}

export function makeEnginePlayer(
  overrides: Partial<Record<string, unknown>> = {},
): Record<string, unknown> {
  return {
    id: "p1",
    name: "Player One",
    position: "Goalkeeper",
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
    traits: [],
    ...overrides,
  };
}

export function makeSnapshot(
  overrides: Partial<Record<string, unknown>> = {},
): Record<string, unknown> {
  return {
    phase: "PreKickOff",
    current_minute: 0,
    home_score: 0,
    away_score: 0,
    possession: "Home",
    ball_zone: "Midfield",
    home_team: {
      id: "home1",
      name: "Home FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: [makeEnginePlayer({ id: "home-p1", name: "Home Keeper" })],
    },
    away_team: {
      id: "away1",
      name: "Away FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: [makeEnginePlayer({ id: "away-p1", name: "Away Keeper" })],
    },
    home_bench: [],
    away_bench: [],
    home_possession_pct: 50,
    away_possession_pct: 50,
    home_stats: emptyTeamStats(),
    away_stats: emptyTeamStats(),
    events: [],
    home_subs_made: 0,
    away_subs_made: 0,
    max_subs: 5,
    home_set_pieces: {
      free_kick_taker: null,
      corner_taker: null,
      penalty_taker: null,
      captain: null,
    },
    away_set_pieces: {
      free_kick_taker: null,
      corner_taker: null,
      penalty_taker: null,
      captain: null,
    },
    substitutions: [],
    allows_extra_time: false,
    home_yellows: {},
    away_yellows: {},
    sent_off: [],
    injured_off: [],
    ...overrides,
  };
}

export function makeGameState(): Record<string, unknown> {
  return {
    clock: {
      current_date: "2026-08-01",
      start_date: "2026-08-01",
    },
    manager: {
      id: "mgr1",
      first_name: "Test",
      last_name: "Manager",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "home1",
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
    teams: [
      {
        id: "home1",
        name: "Home FC",
        short_name: "HOM",
        country: "England",
        city: "Home City",
        stadium_name: "Home Ground",
        stadium_capacity: 20000,
        finance: 1000000,
        manager_id: "mgr1",
        reputation: 50,
        wage_budget: 100000,
        transfer_budget: 500000,
        season_income: 0,
        season_expenses: 0,
        formation: "4-4-2",
        play_style: "Balanced",
        ...defaultTeamTraining,
        founded_year: 1900,
        colors: { primary: "#00ff00", secondary: "#ffffff" },
        starting_xi_ids: [],
        form: [],
        history: [],
      },
      {
        id: "away1",
        name: "Away FC",
        short_name: "AWY",
        country: "England",
        city: "Away City",
        stadium_name: "Away Ground",
        stadium_capacity: 20000,
        finance: 1000000,
        manager_id: null,
        reputation: 50,
        wage_budget: 100000,
        transfer_budget: 500000,
        season_income: 0,
        season_expenses: 0,
        formation: "4-4-2",
        play_style: "Balanced",
        ...defaultTeamTraining,
        founded_year: 1900,
        colors: { primary: "#0000ff", secondary: "#ffffff" },
        starting_xi_ids: [],
        form: [],
        history: [],
      },
    ],
    players: [],
    staff: [],
    messages: [],
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

export function makeGameStateWithFriendly(competition = "Friendly") {
  const base = makeGameState();
  return {
    ...base,
    league: {
      id: "league1",
      name: "Test League",
      fixtures: [
        {
          id: "fix1",
          competition,
          home_team_id: "home1",
          away_team_id: "away1",
          date: "2026-08-01",
          status: "Scheduled",
          result: null,
          round: 1,
          matchday: null,
        },
      ],
      standings: [],
      top_scorers: [],
    },
  };
}
