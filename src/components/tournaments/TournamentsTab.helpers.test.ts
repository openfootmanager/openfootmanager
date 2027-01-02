import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";

import type { FixtureData, LeagueData } from "../../store/gameStore";
import type { KnockoutStage } from "../../store/generated/KnockoutStage";
import type { PlayerNameEntry } from "../../services/competitionsService";
import {
  isKnockoutCompetition,
  localizedRoundName,
  nameTopScorers,
  summarizeCompetitionProgress,
} from "./TournamentsTab.helpers";

function fixture(overrides: Partial<FixtureData> = {}): FixtureData {
  return {
    id: "fixture-1",
    matchday: 1,
    date: "2026-08-10",
    home_team_id: "team-1",
    away_team_id: "team-2",
    competition: "League",
    status: "Scheduled",
    result: null,
    ...overrides,
  } as FixtureData;
}

function played(
  matchday: number,
  homeScorers: string[],
  awayScorers: string[],
  overrides: Partial<FixtureData> = {},
): FixtureData {
  return fixture({
    id: `fixture-${matchday}-${homeScorers.join("")}${awayScorers.join("")}`,
    matchday,
    status: "Completed",
    result: {
      home_goals: homeScorers.length,
      away_goals: awayScorers.length,
      home_scorers: homeScorers.map((player_id, minute) => ({
        player_id,
        minute,
      })),
      away_scorers: awayScorers.map((player_id, minute) => ({
        player_id,
        minute,
      })),
    },
    ...overrides,
  });
}

function name(overrides: Partial<PlayerNameEntry> = {}): PlayerNameEntry {
  return {
    match_name: "A. Player",
    full_name: "Ada Player",
    team_id: "team-1",
    team_name: "Alpha FC",
    ...overrides,
  } as PlayerNameEntry;
}

describe("isKnockoutCompetition", () => {
  it("treats a plain league table as not a knockout", () => {
    expect(isKnockoutCompetition({ rules: { format: "LeagueTable" } } as LeagueData)).toBe(false);
  });

  it("treats any other declared format as a knockout", () => {
    expect(isKnockoutCompetition({ rules: { format: "Knockout" } } as LeagueData)).toBe(true);
  });

  it("falls back to the presence of knockout rounds when there are no rules", () => {
    expect(isKnockoutCompetition({} as LeagueData)).toBe(false);
    expect(isKnockoutCompetition({ knockout_rounds: [] } as unknown as LeagueData)).toBe(false);
    expect(
      isKnockoutCompetition({
        knockout_rounds: [{ name: "Final" }],
      } as unknown as LeagueData),
    ).toBe(true);
  });
});

describe("localizedRoundName", () => {
  const t = ((key: string, options?: { size?: number }) =>
    options?.size ? `${key}:${options.size}` : key) as unknown as TFunction;

  /**
   * Given a round whose stage the backend read from its stored name
   * When it is shown
   * Then the player reads it in their language, with the number of teams where it has one
   */
  it.each<[string, KnockoutStage, string]>([
    ["Final", { kind: "final" }, "tournaments.rounds.final"],
    ["Semifinal", { kind: "semifinal" }, "tournaments.rounds.semifinal"],
    ["Quarterfinal", { kind: "quarterfinal" }, "tournaments.rounds.quarterfinal"],
    ["Round of 6", { kind: "round_of", size: 6 }, "tournaments.rounds.roundOf:6"],
    ["Round of 16", { kind: "round_of", size: 16 }, "tournaments.rounds.roundOf:16"],
    ["Round of 32", { kind: "round_of", size: 32 }, "tournaments.rounds.roundOf:32"],
  ])("translates %s", (name, stage, text) => {
    expect(localizedRoundName(t, { name, stage })).toBe(text);
  });

  /**
   * Given a round the backend gives no stage, whatever its name looks like
   * When it is shown
   * Then the player reads the name as it is stored
   */
  it.each(["Preliminary round", "Round of 16"])("shows %s as it is without a stage", (name) => {
    expect(localizedRoundName(t, { name, stage: null })).toBe(name);
  });
});

describe("summarizeCompetitionProgress", () => {
  it("reports an empty competition as having no matchdays", () => {
    const progress = summarizeCompetitionProgress([]);

    expect(progress.totalMatchdays).toBe(0);
    expect(progress.totalGoals).toBe(0);
    expect(progress.completedMatches).toBe(0);
  });

  it("groups fixtures by matchday in playing order", () => {
    const progress = summarizeCompetitionProgress([
      fixture({ id: "c", matchday: 3 }),
      fixture({ id: "a", matchday: 1 }),
      fixture({ id: "b", matchday: 2 }),
      fixture({ id: "a2", matchday: 1 }),
    ]);

    expect(progress.sortedMatchdays.map(([md]) => md)).toEqual([1, 2, 3]);
    expect(progress.sortedMatchdays[0][1]).toHaveLength(2);
  });

  it("counts a matchday complete only when every fixture in it is", () => {
    const progress = summarizeCompetitionProgress([
      played(1, ["p1"], []),
      played(1, [], []),
      played(2, ["p1"], []),
      fixture({ id: "pending", matchday: 2 }),
    ]);

    expect(progress.completedMatchdays).toBe(1);
    expect(progress.totalMatchdays).toBe(2);
  });

  it("counts matches and goals once every matchday has played out", () => {
    const progress = summarizeCompetitionProgress([
      played(1, ["p1"], ["p2"]),
      played(2, [], ["p2"]),
    ]);

    expect(progress.completedMatches).toBe(2);
    expect(progress.totalGoals).toBe(3);
  });

  it("counts goals from results only, ignoring unplayed fixtures", () => {
    const progress = summarizeCompetitionProgress([
      played(1, ["p1", "p1"], ["p2"]),
      fixture({ id: "later", matchday: 2 }),
    ]);

    expect(progress.totalGoals).toBe(3);
    expect(progress.completedMatches).toBe(1);
  });
});

describe("nameTopScorers", () => {
  /**
   * Given three scorers in the backend's order, two of them level on goals, and no name for the third
   * When they are named for the page
   * Then the two stay in the order they came in, and the third is not shown as a blank row
   */
  it("keeps the order the backend gives and drops a scorer it has no name for", () => {
    const names = { p1: name({ match_name: "One" }), p2: name({ match_name: "Two" }) };

    const scorers = nameTopScorers(
      [
        { player_id: "p2", goals: 3 },
        { player_id: "p1", goals: 3 },
        { player_id: "unknown", goals: 1 },
      ],
      names,
    );

    expect(scorers).toEqual([
      { playerId: "p2", playerName: names.p2, goals: 3 },
      { playerId: "p1", playerName: names.p1, goals: 3 },
    ]);
  });
});
