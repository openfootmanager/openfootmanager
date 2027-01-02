import { afterAll, beforeAll, describe, expect, it } from "vitest";

import i18n, { i18nReady } from "../i18n";
import type { FixtureCompetition, GameStateData, LeagueData } from "../store/types";
import {
  competitionsOnShow,
  getClubFixtures,
  getFixtureCompetitionName,
  getFixtureDisplayLabel,
  getUserCompetition,
  getUserNextFixture,
} from "./fixtures";

let previousLanguage: string;

beforeAll(async () => {
  await i18nReady;
  previousLanguage = i18n.language;
  await i18n.changeLanguage("en");
  await i18n.loadLanguages("pt-BR");
});

afterAll(async () => {
  await i18n.changeLanguage(previousLanguage);
});

function label(competition: FixtureCompetition, competitionName?: string): string {
  return getFixtureDisplayLabel(i18n.t, { competition, matchday: 3 }, competitionName);
}

describe("getFixtureDisplayLabel", () => {
  it("labels a league fixture with its matchday", () => {
    expect(label("League", "Premier Division")).toBe("Matchday 3");
  });

  it("labels friendlies and pre-season tournaments by what they are", () => {
    expect(label("Friendly", "Premier Division")).toBe("Friendly");
    expect(label("PreseasonTournament")).toBe("Preseason Tournament");
  });

  it.each<[FixtureCompetition, string]>([
    ["Cup", "Cup"],
    ["ContinentalClub", "Continental Club"],
    ["InternationalClub", "International Club"],
    ["InternationalNation", "International Nation"],
    ["FriendlyCup", "Friendly Cup"],
  ])("labels a %s fixture by its competition kind when the name is unknown", (kind, expected) => {
    expect(label(kind)).toBe(expected);
  });

  it.each<FixtureCompetition>([
    "Cup",
    "ContinentalClub",
    "InternationalClub",
    "InternationalNation",
    "FriendlyCup",
  ])("labels a %s fixture with its competition name when one is given", (kind) => {
    expect(label(kind, "Copa Libertadores")).toBe("Copa Libertadores");
  });
});

describe("getFixtureCompetitionName", () => {
  it("translates a named World Cup in the requested locale", () => {
    const gameState = {
      competitions: [
        {
          id: "world-cup-2026",
          name: "2026 World Cup",
          name_key: "tournaments.competitions.worldCup",
          season: 2026,
          fixtures: [],
          standings: [],
        },
      ],
    };

    expect(
      getFixtureCompetitionName(
        gameState,
        { competition_id: "world-cup-2026" },
        i18n.getFixedT("pt-BR"),
      ),
    ).toBe("Copa do Mundo 2026");
  });
});

describe("getUserCompetition", () => {
  const mirror = { id: "league-1", name: "First Division" } as LeagueData;
  const stint = { team_id: "t1", team_name: "Alpha FC" } as never;
  const game = (team_id: string | null, career_history: never[]) =>
    ({
      manager: { team_id, career_history },
      competitions: [],
      league: mirror,
    }) as unknown as Parameters<typeof getUserCompetition>[0];

  /**
   * Given a club playing in a cup and a regional league the game has selected
   * When the cup comes first in the list
   * Then the cards read the live league table for the selected id.
   */
  it("reads the regional league selected by the game ahead of a cup", () => {
    const state = game("t1", []);
    const league = {
      ...mirror,
      kind: "League",
      scope: "Regional",
      participant_ids: ["t1"],
      fixtures: [],
      standings: [],
    };
    state.competitions = [{ ...league, id: "cup", kind: "Cup" }, league];

    expect(getUserCompetition(state)).toBe(league);
  });

  /**
   * Given the game still names the previous club's league
   * When the manager takes a club in another league
   * Then the previous club's league cannot win the selection.
   */
  it("ignores a league the club does not play in", () => {
    const state = game("t1", []);
    const league = {
      ...mirror,
      kind: "League",
      scope: "Domestic",
      participant_ids: ["t1"],
      fixtures: [],
      standings: [],
      id: "new",
    };
    state.competitions = [{ ...league, id: mirror.id, participant_ids: ["other"] }, league];

    expect(getUserCompetition(state)).toBe(league);
  });

  /**
   * Given a manager sacked from a club (no club now, one in his history), and the mirror the game
   *       keeps on his last club's league
   * When the screens ask for his competition
   * Then they get it: a sacked manager reads the league he left
   */
  it("gives a sacked manager the mirror, which follows his last club", () => {
    expect(getUserCompetition(game(null, [stint]))).toBe(mirror);
  });

  /**
   * Given a manager who has never had a club, and the mirror on the world's first competition
   *       (kept there for the season's rollover)
   * When the screens ask for his competition
   * Then they get nothing: the Home screens show him none of a league he has nothing to do with
   */
  it("gives a manager who never had a club no competition", () => {
    expect(getUserCompetition(game(null, []))).toBeNull();
  });

  /**
   * Given an employed manager in a save with only the legacy mirror
   * When the screens ask for his competition
   * Then they get the mirror, as before
   */
  it("keeps the legacy mirror for an employed manager of an old save", () => {
    expect(getUserCompetition(game("t1", []))).toBe(mirror);
  });
});

describe("the club's own matches", () => {
  const match = (id: string, date: string, home: string, away: string) => ({
    id,
    date,
    matchday: 1,
    home_team_id: home,
    away_team_id: away,
    status: "Scheduled",
  });
  const competition = (id: string, fixtures: ReturnType<typeof match>[]) => ({
    id,
    participant_ids: [],
    standings: [],
    fixtures,
  });
  const abroad = competition("ar-d1", [match("abroad", "2036-05-01", "x1", "x2")]);
  const league = competition("eng-d2", [
    match("league-match", "2036-05-08", "t1", "t2"),
    match("others", "2036-05-02", "t2", "t3"),
  ]);
  const cup = competition("eng-cup", [match("cup-tie", "2036-05-04", "t3", "t1")]);
  const quiet = competition("fr-d1", [match("quiet", "2036-05-01", "y1", "y2")]);
  const game = (overrides: Record<string, unknown> = {}) =>
    ({
      manager: { team_id: "t1", career_history: [] },
      competitions: [abroad, league, cup, quiet],
      followed_competition_ids: ["ar-d1"],
      league: null,
      ...overrides,
    }) as unknown as GameStateData;
  const onShow = ({ competitions, followed_competition_ids, manager }: GameStateData) =>
    competitionsOnShow(competitions ?? [], followed_competition_ids ?? [], manager.team_id).map(
      (shown) => shown.id,
    );

  /**
   * Given a career that follows only a league abroad, and a club with a league and a cup to play
   * When the club's matches and its next one are asked for
   * Then they come from both, though neither is followed, and no other club's match is among them.
   */
  it("come from every competition, followed or not", () => {
    expect(getClubFixtures(game()).map((fixture) => fixture.id)).toEqual([
      "league-match",
      "cup-tie",
    ]);
    expect(getUserNextFixture(game())?.id).toBe("cup-tie");
  });

  /**
   * Given a package club with the id of a national side, which plays before the club does
   * When the club's matches and its next one are asked for
   * Then the national side's match is not among them
   */
  it.each([
    ["by its competition", { kind: "InternationalNation" }, {}],
    ["by its fixture", {}, { competition: "InternationalNation" }],
  ])("leave out a national team with the club's id, told %s", (_told, kind, fixtureKind) => {
    const nations = {
      ...competition("nations", [
        { ...match("international", "2036-05-01", "t1", "nt-ar"), ...fixtureKind },
      ]),
      ...kind,
    };
    const withNations = game({ competitions: [nations, league, cup] });

    expect(getClubFixtures(withNations).map((fixture) => fixture.id)).toEqual([
      "league-match",
      "cup-tie",
    ]);
    expect(getUserNextFixture(withNations)?.id).toBe("cup-tie");
  });

  /** Given a save from before the list of competitions, then its one league is read. */
  it("come from the legacy league of an old save", () => {
    const old = game({ competitions: [], followed_competition_ids: [], league });

    expect(getClubFixtures(old).map((fixture) => fixture.id)).toEqual(["league-match"]);
  });

  /** Given a manager with no club, then there are none. */
  it("are none without a club", () => {
    expect(getClubFixtures(game({ manager: { team_id: null } }))).toEqual([]);
  });

  /**
   * Given the same career
   * When a screen lists the competitions to browse
   * Then the followed one and the club's own two are listed, and the rest of the world is not.
   */
  it("bring their competitions onto the screens beside the followed ones", () => {
    expect(onShow(game())).toEqual(["ar-d1", "eng-d2", "eng-cup"]);
  });

  /**
   * Given a package club with the id of a national side, whose tournament the career may follow
   * When a screen lists the competitions to browse
   * Then the tournament is listed only when it is followed
   */
  it.each([
    { followed: ["ar-d1"], shown: ["ar-d1", "eng-d2", "eng-cup"] },
    { followed: ["ar-d1", "nations"], shown: ["nations", "ar-d1", "eng-d2", "eng-cup"] },
  ])("list a national side's tournament only if followed, following $followed", (career) => {
    const nations = {
      ...competition("nations", [match("international", "2036-05-01", "t1", "nt-ar")]),
      kind: "InternationalNation",
    };
    const withNations = game({
      competitions: [nations, abroad, league, cup, quiet],
      followed_competition_ids: career.followed,
    });

    expect(onShow(withNations)).toEqual(career.shown);
  });
});
