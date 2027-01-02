import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { LeagueData } from "../../store/gameStore";
import CompetitionsOverview from "./CompetitionsOverview";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, string | number>) => {
      if (key === "nations.ar") return "Argentina";
      if (key === "tournaments.competitions.tierDivision") {
        return `${options?.country} Division ${options?.tier}`;
      }
      if (key === "tournaments.competitions.phaseOpening") return "Opening tournament";
      if (key === "tournaments.competitions.phaseClosing") return "Closing tournament";
      if (key === "schedule.season") return `Season ${options?.number}`;
      if (key === "tournaments.competitions.statusNotStarted") return "Not started";
      if (key === "tournaments.competitions.statusInProgress") return "In progress";
      if (key === "tournaments.competitions.statusCompleted") return "Completed";
      return key;
    },
  }),
}));

describe("CompetitionsOverview", () => {
  /**
   * Given a friendly cup whose only tie is played, so that it has no competitive match at all, and
   *       which the backend says is finished; and others it says have not started and are running
   * When the list renders
   * Then each row says what the backend says, and the friendly cup is not "not started"
   */
  it("says where each competition stands as the backend does, friendly cups too", () => {
    const competition = (
      id: string,
      edition_status: LeagueData["edition_status"],
      fixtures: LeagueData["fixtures"] = [],
    ): LeagueData => ({
      id,
      name: id,
      season: 2026,
      scope: "Domestic",
      participant_ids: [],
      standings: [],
      fixtures,
      edition_status,
    });
    const playedFriendlyTie: LeagueData["fixtures"][number] = {
      competitive: false,
      advancing_team_id: "t1",
      id: "tie",
      matchday: 1,
      date: "2026-07-10",
      home_team_id: "t1",
      away_team_id: "t2",
      competition: "FriendlyCup",
      status: "Completed",
      result: { home_goals: 1, away_goals: 0, home_scorers: [], away_scorers: [] },
    };

    render(
      <CompetitionsOverview
        competitions={[
          competition("Summer Cup", "finished", [playedFriendlyTie]),
          competition("National Cup", "not_started"),
          competition("First Division", "running"),
        ]}
        userTeamId={null}
        onSelect={vi.fn()}
      />,
    );

    expect(screen.getByRole("button", { name: /Summer Cup.*Completed/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /National Cup.*Not started/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /First Division.*In progress/ })).toBeInTheDocument();
  });

  /**
   * Given opening and closing competitions in the same tier
   * When their rows render
   * Then each localized label keeps its season phase visible
   */
  it("shows the phase in split-season competition names", () => {
    const competition = (id: string, phase: "opening" | "closing"): LeagueData => ({
      id,
      name: `Argentina Division 3 ${phase}`,
      name_key: "tournaments.competitions.tierDivision",
      country_id: "AR",
      kind: "League",
      scope: "Domestic",
      season: 2032,
      participant_ids: ["team-1"],
      fixtures: [],
      standings: [],
      calendar: {
        definition_id: `ar-d3-${phase}`,
        edition_basis: { kind: "calendarYear" },
        league_legs: 2,
        matchday_gap_days: null,
        season: { division: { familyId: "ar-league", tier: 3, phase } },
      },
    });

    render(
      <CompetitionsOverview
        competitions={[
          competition("ar-apertura", "opening"),
          competition("ar-clausura", "closing"),
        ]}
        userTeamId="team-1"
        onSelect={vi.fn()}
      />,
    );

    expect(
      screen.getByRole("button", { name: /Argentina Division 3 Opening tournament/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Argentina Division 3 Closing tournament/ }),
    ).toBeInTheDocument();
  });
});
