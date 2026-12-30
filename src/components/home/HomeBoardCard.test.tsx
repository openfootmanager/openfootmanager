import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeAll, describe, expect, it } from "vitest";

import { i18nReady } from "../../i18n";
import type { NamedCompetition } from "../../lib/competitionName";
import type { BoardObjective } from "../../store/gameStore";
import type { BoardExpectationView } from "../../store/generated/BoardExpectationView";
import type { ManagerStanding } from "../../store/generated/ManagerStanding";
import { BOARD_CARD_ID } from "./boardCardId";
import HomeBoardCard from "./HomeBoardCard";

beforeAll(async () => {
  await i18nReady;
});

/** A whole-edition mandate of 5th or 52 points from 38 matches, 20 judged and off course. */
function expectation(overrides: Partial<BoardExpectationView> = {}): BoardExpectationView {
  return {
    competition_id: "l1",
    competition_name: "Premier Division",
    season: 2026,
    in_play: true,
    scope: "full_edition",
    position_target: 5,
    points_floor: 52,
    requested_points: 57.5,
    games: 38,
    expected_wins: 15,
    progress: { place: 8, clubs: 20, points: 26, won: 7, played: 20, remaining: 18 },
    pace: {
      judged: 20,
      earned: 26,
      expected: 30.4,
      line: 27.8,
      on_course_from: 28,
      on_course: false,
    },
    basis: {
      ovr_rank: 6,
      clubs: 20,
      squad_points: 54.5,
      last_season_points: 1.5,
      ambition: [
        { factor: "honours", points: 2 },
        { factor: "resources", points: -0.5 },
      ],
      season_limit_points: 0,
    },
    pressure: { results: -9, finance: -2, review: 0, drift: 1, cause: "results" },
    ...overrides,
  };
}

function standing(overrides: Partial<ManagerStanding> = {}): ManagerStanding {
  return {
    board: "concerned",
    fans: "mixed",
    warning: "none",
    warning_cause: "results",
    demands: { met: 0, total: 1, wage_budget_kept: null },
    objectives: "current_target",
    ...overrides,
  };
}

function draw(
  view: BoardExpectationView | null,
  options: {
    /** Null for a standing that has not answered. */
    standing?: ManagerStanding | null;
    /** Whether the board's answers are in; they are unless a test says otherwise. */
    settled?: boolean;
    objectives?: BoardObjective[];
    competitions?: NamedCompetition[];
  } = {},
) {
  return render(
    <HomeBoardCard
      expectation={view}
      standing={options.standing === undefined ? standing() : options.standing}
      settled={options.settled ?? true}
      objectives={options.objectives ?? []}
      satisfaction={40}
      competitions={options.competitions}
    />,
  );
}

function row(
  objective_type: BoardObjective["objective_type"],
  target: number,
  met = false,
): BoardObjective {
  return { id: `obj_${objective_type}`, description: objective_type, target, objective_type, met };
}

/** The rows a mandate sets: its place, its points and its wins, all met or none. */
function mandateRows(place: number, points: number, wins: number, met = false): BoardObjective[] {
  return [
    row("LeaguePosition", place, met),
    row("LeaguePoints", points, met),
    row("Wins", wins, met),
    row("FinancialStability", 100, met),
  ];
}

describe("HomeBoardCard", () => {
  /**
   * Given a whole-edition mandate of 5th or 52 points, the club 8th of 20 with 26 points from 20
   * When the card is drawn
   * Then it reads the target and the progress in words, from the backend's place and points
   */
  it("reads the target and the progress as the board counts them", () => {
    draw(expectation());

    expect(screen.getByText("Target: 5th or better, or 52 points")).toBeInTheDocument();
    expect(
      screen.getByText("Now 8th of 20 · 26 pts from 20 played · 18 to play"),
    ).toBeInTheDocument();
  });

  /**
   * Given the target set in a generated league, whose stored name is English and whose name key
   *       is a template for its nation
   * When the card is drawn
   * Then the league reads by its key, in the player's language, as the sidebar has it; a league
   *      with no key keeps its own name
   */
  it("names the target's league in the player's language", () => {
    const { unmount } = draw(expectation(), {
      competitions: [
        {
          id: "l1",
          name: "Premier Division",
          name_key: "tournaments.competitions.league",
          country_id: "SCO",
        },
      ],
    });
    expect(screen.getByText("Scotland League")).toBeInTheDocument();
    unmount();

    draw(expectation(), { competitions: [{ id: "l1", name: "Premier Division" }] });
    expect(screen.getByText("Premier Division")).toBeInTheDocument();
  });

  /**
   * Given 26 points from 20 judged matches, which the guard reads off course and on course from 28
   * When the card is drawn
   * Then it says off course in words beside an icon, and gives the guard's own points to be on
   *      course from and its expectation
   */
  it("says off course in words with the guard's own numbers", () => {
    draw(expectation());

    const status = screen.getByText("Off course");
    expect(status.closest("p")?.querySelector("svg")).not.toBeNull();
    expect(
      screen.getByText(
        "26 pts from 20 judged matches. On course from 28 pts; the board expected 30.4.",
      ),
    ).toBeInTheDocument();
  });

  /**
   * Given two draws under a line of 2 and a rounding error, which the guard reads off course and on
   *       course from 3
   * When the card is drawn
   * Then the points to reach are the guard's 3: worked out from the line here they could read 2, the
   *      points the club already has, under a verdict of off course
   */
  it("never gives a line the club has reached while it says off course", () => {
    draw(
      expectation({
        pace: {
          judged: 2,
          earned: 2,
          expected: 2.7582797438952573,
          line: 2.0000000000000004,
          on_course_from: 3,
          on_course: false,
        },
      }),
    );

    expect(screen.getByText("Off course")).toBeInTheDocument();
    expect(
      screen.getByText(
        "2 pts from 2 judged matches. On course from 3 pts; the board expected 2.8.",
      ),
    ).toBeInTheDocument();
  });

  /**
   * Given the guard reads the same matches on course
   * When the card is drawn
   * Then it says on course, and not off course
   */
  it("says on course when the guard does", () => {
    draw(
      expectation({
        pace: {
          judged: 20,
          earned: 29,
          expected: 30.4,
          line: 27.8,
          on_course_from: 28,
          on_course: true,
        },
      }),
    );

    expect(screen.getByText("On course")).toBeInTheDocument();
    expect(screen.queryByText("Off course")).not.toBeInTheDocument();
  });

  /**
   * Given the edition before its first match, nothing judged: a season's opening, or the gap
   *       between the phases of a split season
   * When the card is drawn
   * Then it shows the target and says its first match is still to come, with no course verdict and
   *      no place: either would be vacuous, the table being an order of clubs with no points. It
   *      does not say the season has not started, which is untrue between two phases
   */
  it("gives no verdict before the first match the target covers", () => {
    draw(
      expectation({
        in_play: false,
        progress: { place: 3, clubs: 20, points: 0, won: 0, played: 0, remaining: 38 },
        pace: { judged: 0, earned: 0, expected: 0, line: 0, on_course_from: 0, on_course: true },
      }),
    );

    expect(screen.getByText("Target: 5th or better, or 52 points")).toBeInTheDocument();
    expect(
      screen.getByText("The first match this target covers is still to come."),
    ).toBeInTheDocument();
    expect(screen.queryByText(/has not started/)).not.toBeInTheDocument();
    expect(screen.getByText("0 pts from 0 played · 38 to play")).toBeInTheDocument();
    expect(screen.queryByText(/3rd of 20/)).not.toBeInTheDocument();
    expect(screen.queryByText("On course")).not.toBeInTheDocument();
  });

  /**
   * Given an edition in play but no match of the user's judged yet (a takeover before its first
   *       match), which the guard reads as on course
   * When the card is drawn
   * Then it says nothing is judged yet and gives no course verdict
   */
  it("gives no verdict before its first judged match", () => {
    draw(
      expectation({
        in_play: true,
        progress: { place: 12, clubs: 20, points: 0, won: 0, played: 0, remaining: 18 },
        pace: { judged: 0, earned: 0, expected: 0, line: 0, on_course_from: 0, on_course: true },
      }),
    );

    expect(screen.getByText("No match judged yet.")).toBeInTheDocument();
    expect(screen.queryByText("On course")).not.toBeInTheDocument();
    expect(screen.queryByText("Off course")).not.toBeInTheDocument();
  });

  /**
   * Given a contract for the 18 matches left at a takeover: points only, no place
   * When the card is drawn
   * Then the target names the points and the matches since the takeover
   */
  it("names a takeover contract in points only", () => {
    draw(
      expectation({ scope: "matches_left", position_target: null, points_floor: 21, games: 18 }),
    );

    expect(
      screen.getByText("Target: 21 points from the 18 matches left when you took over"),
    ).toBeInTheDocument();
  });

  /**
   * Given the why disclosure closed
   * When the player opens it
   * Then the panel it controls, hidden until then, shows; the button says it is expanded; and the
   *      panel lists the squad's rank and worth, last season's form and each ambition factor with
   *      its signed points
   */
  it("opens the board's reasons by a button that says it is expanded", () => {
    draw(expectation());
    const button = screen.getByRole("button", { name: "Why the board expects this" });
    const panel = document.getElementById(button.getAttribute("aria-controls") ?? "");
    expect(panel).not.toBeNull();
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(panel).not.toBeVisible();

    fireEvent.click(button);

    expect(button).toHaveAttribute("aria-expanded", "true");
    expect(panel).toBeVisible();
    const reasons = within(panel as HTMLElement);
    expect(
      reasons.getByText("Squad rated 6 of 20 by Club OVR: worth 54.5 pts"),
    ).toBeInTheDocument();
    expect(reasons.getByText("Last season's form: +1.5 pts")).toBeInTheDocument();
    expect(reasons.getByText("Honours: +2 pts")).toBeInTheDocument();
    expect(reasons.getByText("Resources: -0.5 pts")).toBeInTheDocument();
    expect(reasons.queryByText(/Held within/)).not.toBeInTheDocument();
  });

  /**
   * Given a mandate asking for 57.5 points whose target is 52, the floor a margin under the request
   * When the player opens the reasons
   * Then the margin is the last reason, so the reasons lead to the 52 the target names
   */
  it("ends the reasons on the margin that leads from the request to the target", () => {
    draw(expectation());

    fireEvent.click(screen.getByRole("button", { name: "Why the board expects this" }));

    expect(screen.getByText("Margin the board allows: -5.5 pts")).toBeInTheDocument();
  });

  /**
   * Given a squad worth 52.4073 points, +1.14 for resources, -0.38 for the staff and a target of 48
   * When the player opens the reasons
   * Then the points listed add up to the 48 the target names, not to the 47.9 they make when each
   *      is rounded by itself
   */
  it("lists reasons that add up to the target it names", () => {
    draw(
      expectation({
        points_floor: 48,
        requested_points: 53.1673,
        basis: {
          ovr_rank: 6,
          clubs: 20,
          squad_points: 52.4073,
          last_season_points: 0,
          ambition: [
            { factor: "resources", points: 1.14 },
            { factor: "staff", points: -0.38 },
          ],
          season_limit_points: 0,
        },
      }),
    );

    fireEvent.click(screen.getByRole("button", { name: "Why the board expects this" }));

    const button = screen.getByRole("button", { name: "Why the board expects this" });
    const panel = document.getElementById(button.getAttribute("aria-controls") ?? "");
    const listed = within(panel as HTMLElement)
      .getAllByRole("listitem")
      .map((reason) => Number(/([+-]?[\d.]+) pts$/.exec(reason.textContent ?? "")?.[1]));
    expect(listed).toEqual([52.4, 1.2, -0.4, -5.2]);
    expect(listed.reduce((sum, points) => sum + points, 0)).toBeCloseTo(48, 9);
  });

  /**
   * Given a contract for the matches left whose parts came to more than those matches can give,
   *       held 1.2 points lower
   * When the player opens the reasons
   * Then the hold is its own reason, so the reasons add up to the points asked
   */
  it("names the points the matches held the request to", () => {
    const view = expectation();
    draw({ ...view, basis: view.basis && { ...view.basis, season_limit_points: -1.2 } });

    fireEvent.click(screen.getByRole("button", { name: "Why the board expects this" }));

    expect(screen.getByText("Held within what the matches can give: -1.2 pts")).toBeInTheDocument();
  });

  /**
   * Given a career's first season: no last season to carry form from, no recent finishes, and a
   *       share of honours that rounds to nothing
   * When the player opens the reasons
   * Then only the reasons that move the target are listed: "last season's form: 0" would claim a
   *      season that was never played
   */
  it("leaves out the reasons worth nothing, as in a first season", () => {
    const view = expectation();
    draw({
      ...view,
      basis: view.basis && {
        ...view.basis,
        last_season_points: 0,
        ambition: [
          { factor: "recent_finishes", points: 0 },
          { factor: "honours", points: -0.04 },
          { factor: "staff", points: 1 },
        ],
      },
    });

    fireEvent.click(screen.getByRole("button", { name: "Why the board expects this" }));

    expect(screen.getByText("Coaching staff: +1 pts")).toBeInTheDocument();
    expect(screen.queryByText(/Last season's form/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Recent finishes/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Honours/)).not.toBeInTheDocument();
  });

  /**
   * Given the board's target answered and the standing still to come, or failed
   * When the card is drawn
   * Then the target stands alone: the mandate's saved rows, which repeat it, are not drawn under it
   */
  it("shows the target alone until the standing answers", () => {
    draw(expectation(), { standing: null, objectives: mandateRows(5, 52, 15) });

    expect(screen.getByText("Target: 5th or better, or 52 points")).toBeInTheDocument();
    expect(screen.queryByText("LeaguePosition")).not.toBeInTheDocument();
    expect(screen.queryByText("In Progress")).not.toBeInTheDocument();
  });

  /**
   * Given a takeover contract hoping for 6 wins from the matches left, whose saved row reads 10: the
   *       4 the club already had, and those 6
   * When the card is drawn
   * Then it hopes for the 6: the target above it covers the matches left only
   */
  it("hopes for the wins of the matches a takeover target covers", () => {
    draw(
      expectation({
        scope: "matches_left",
        position_target: null,
        points_floor: 21,
        games: 18,
        expected_wins: 6,
      }),
      { objectives: [row("LeaguePoints", 38), row("Wins", 10)] },
    );

    expect(screen.getByText("Hoped for, not judged: 6 league wins")).toBeInTheDocument();
    expect(screen.queryByText(/10 league wins/)).not.toBeInTheDocument();
  });

  /**
   * Given a split season between its phases: the saved rows are the first phase's, with 9 wins, and
   *       the board already shows the second phase's target, with 7
   * When the card is drawn
   * Then it hopes for the 7 of the target it names
   */
  it("hopes for the wins of the phase whose target it names", () => {
    draw(expectation({ in_play: false, points_floor: 28, games: 19, expected_wins: 7 }), {
      objectives: mandateRows(5, 31, 9),
    });

    expect(screen.getByText("Target: 5th or better, or 28 points")).toBeInTheDocument();
    expect(screen.getByText("Hoped for, not judged: 7 league wins")).toBeInTheDocument();
    expect(screen.queryByText(/9 league wins/)).not.toBeInTheDocument();
  });

  /**
   * Given a contract for so few matches that the board hopes for no win from them
   * When the card is drawn
   * Then it says nothing of wins
   */
  it("says nothing of wins when it hopes for none", () => {
    draw(expectation({ expected_wins: 0 }), { objectives: mandateRows(5, 52, 0) });

    expect(screen.queryByText(/league wins/)).not.toBeInTheDocument();
  });

  /**
   * Given a mandate season whose edition is over while another division still plays, so the board
   *       has no target to show, and a club asked for 1st or 48 points that came 2nd on its points:
   *       the board marks both rows met
   * When the card is drawn
   * Then the two are one target with no status of its own, so a club in 2nd is not told it finished
   *      1st; the wins are a note with no badge; and the backend's count says the target is met
   */
  it("keeps a finished mandate one target, with no status on its place", () => {
    draw(null, {
      standing: standing({ demands: { met: 1, total: 1, wage_budget_kept: true } }),
      objectives: mandateRows(1, 48, 13, true),
    });

    expect(screen.getByText("Target: 1st or better, or 48 points")).toBeInTheDocument();
    expect(screen.getByText("Hoped for, not judged: 13 league wins")).toBeInTheDocument();
    expect(screen.queryByText("LeaguePosition")).not.toBeInTheDocument();
    expect(screen.queryByText("Met")).not.toBeInTheDocument();
    expect(screen.getByText("1/1 objectives met — Board satisfaction: 40%")).toBeInTheDocument();
    expect(screen.getByText("Wage budget kept")).toBeInTheDocument();
  });

  /**
   * Given a mandate season with the board's view of its target missing, and a standing that says
   *       the saved rows are the current target's
   * When the card is drawn
   * Then the saved rows are one target, points alone for a takeover, and nothing has a badge
   */
  it("shows the current target's saved rows as one target while the board's view is missing", () => {
    const { unmount } = draw(null, { objectives: mandateRows(5, 52, 15) });
    expect(screen.getByText("Target: 5th or better, or 52 points")).toBeInTheDocument();
    expect(screen.queryByText("In Progress")).not.toBeInTheDocument();
    unmount();

    draw(null, { objectives: [row("LeaguePoints", 38), row("Wins", 10)] });
    expect(screen.getByText("Target: 38 points")).toBeInTheDocument();
    expect(screen.queryByText("In Progress")).not.toBeInTheDocument();
  });

  /**
   * Given a split season whose first phase, asked for 31 points and 9 wins, is over and was met,
   *       and the request for the second phase's target failed
   * When the card is drawn
   * Then it says the current target can't be shown, with none of the first phase's points, wins or
   *      count; what the standing says of today stays: the satisfaction and the wage budget
   */
  it("never shows an earlier phase's target as the current one", () => {
    draw(null, {
      standing: standing({
        demands: { met: 1, total: 1, wage_budget_kept: true },
        objectives: "earlier_target",
      }),
      objectives: mandateRows(5, 31, 9, true),
    });

    expect(screen.getByText("The current target can't be shown right now.")).toBeInTheDocument();
    expect(screen.queryByText(/^Target:/)).not.toBeInTheDocument();
    expect(screen.queryByText(/league wins/)).not.toBeInTheDocument();
    expect(screen.queryByText(/objectives met/)).not.toBeInTheDocument();
    expect(screen.getByText("Board satisfaction: 40%")).toBeInTheDocument();
    expect(screen.getByText("Wage budget kept")).toBeInTheDocument();
  });

  /**
   * Given a mandate's saved rows and no answer to say which target they are: both requests still
   *       out, and then both failed
   * When the card is drawn
   * Then neither shows the rows as the target; only the failure says it can't be shown
   */
  it("says the target can't be shown only once the requests have failed", () => {
    const rows = mandateRows(5, 31, 9);
    const { unmount } = draw(null, { standing: null, settled: false, objectives: rows });
    expect(screen.getByRole("region", { name: "Board Objectives" })).toBeInTheDocument();
    expect(screen.queryByText(/^Target:/)).not.toBeInTheDocument();
    expect(screen.queryByText(/can't be shown/)).not.toBeInTheDocument();
    unmount();

    draw(null, { standing: null, objectives: rows });
    expect(screen.getByText("The current target can't be shown right now.")).toBeInTheDocument();
    expect(screen.queryByText(/^Target:/)).not.toBeInTheDocument();
    expect(screen.queryByText(/league wins/)).not.toBeInTheDocument();
  });

  /**
   * Given an older save still on the objectives it was given, with the next edition's mandate
   *       already set
   * When the card is drawn
   * Then its objectives stay listed and counted, each a demand of the season under way
   */
  it("keeps an older save's objectives beside the next season's target", () => {
    draw(expectation({ in_play: false }), {
      standing: standing({
        demands: { met: 1, total: 2, wage_budget_kept: null },
        objectives: "demands",
      }),
      objectives: [row("LeaguePosition", 8), row("Wins", 14, true)],
    });

    expect(screen.getByText("LeaguePosition")).toBeInTheDocument();
    expect(screen.getByText("Met")).toBeInTheDocument();
    expect(screen.queryByText(/Hoped for/)).not.toBeInTheDocument();
    expect(screen.getByText("1/2 objectives met — Board satisfaction: 40%")).toBeInTheDocument();
  });

  /**
   * Given a mandate with a league target, a wage budget kept and 15 wins hoped for, 7 of them won
   * When the card is drawn
   * Then each is followed in its own card: the target with its verdict, the budget with its
   *      status, and the wins with the count so far and the words that they are not judged
   */
  it("follows each objective in a card of its own", () => {
    draw(expectation(), {
      standing: standing({ demands: { met: 0, total: 1, wage_budget_kept: true } }),
      objectives: mandateRows(5, 52, 15),
    });

    const cardOf = (name: string) =>
      within(screen.getByRole("heading", { level: 4, name }).closest("li") as HTMLElement);
    expect(screen.getAllByRole("heading", { level: 4 })).toHaveLength(3);
    expect(cardOf("League target").getByText("Off course")).toBeInTheDocument();
    expect(cardOf("Wage budget").getByText("Wage budget kept")).toBeInTheDocument();
    expect(cardOf("League wins").getByText("7 of 15 so far")).toBeInTheDocument();
    expect(
      cardOf("League wins").getByText("Hoped for, not judged: 15 league wins"),
    ).toBeInTheDocument();
  });

  /**
   * Given the saved rows standing in for the board's view, which alone counts the wins
   * When the card is drawn
   * Then the wins card gives the wins hoped for and claims no count so far
   */
  it("claims no wins so far while the board's view is missing", () => {
    draw(null, { objectives: mandateRows(5, 52, 15) });

    expect(screen.getByText("Hoped for, not judged: 15 league wins")).toBeInTheDocument();
    expect(screen.queryByText(/so far/)).not.toBeInTheDocument();
  });

  /**
   * Given an older save with two objectives, one met
   * When the card is drawn
   * Then each has its own card, titled by the objective and with its own status
   */
  it("gives each objective of an older save its own card", () => {
    draw(null, {
      standing: standing({ objectives: "demands" }),
      objectives: [row("LeaguePosition", 8), row("Wins", 14, true)],
    });

    const cards = screen.getAllByRole("listitem");
    expect(cards).toHaveLength(2);
    expect(within(cards[0]).getByRole("heading", { name: "LeaguePosition" })).toBeInTheDocument();
    expect(within(cards[0]).getByText("In Progress")).toBeInTheDocument();
    expect(within(cards[1]).getByRole("heading", { name: "Wins" })).toBeInTheDocument();
    expect(within(cards[1]).getByText("Met")).toBeInTheDocument();
  });

  /**
   * Given the dashboard's board alert, which leads to this card by its id
   * When the card is drawn
   * Then the card is a named region under that id that can take focus
   */
  it("is a named region the board's alert can lead to", () => {
    draw(expectation());

    const card = screen.getByRole("region", { name: "Board Objectives" });
    expect(card).toHaveAttribute("id", BOARD_CARD_ID);
    card.focus();
    expect(card).toHaveFocus();
  });

  /**
   * Given a mandate the board set without a forecast
   * When the card is drawn
   * Then there is no reasons button to open onto nothing
   */
  it("has no reasons button without a forecast", () => {
    draw(expectation({ basis: null }));

    expect(
      screen.queryByRole("button", { name: "Why the board expects this" }),
    ).not.toBeInTheDocument();
  });

  /**
   * Given the board's warning on record, blamed on results and finances
   * When the card is drawn
   * Then it says what the board blames, as the letter did; with no warning it says nothing
   */
  it("says what the board blames while a warning stands", () => {
    const { unmount } = draw(expectation(), {
      standing: standing({ warning: "warned", warning_cause: "both" }),
    });
    expect(
      screen.getByText("The board blames your results and the club's finances."),
    ).toBeInTheDocument();
    unmount();

    draw(expectation());
    expect(screen.queryByText(/The board blames/)).not.toBeInTheDocument();
  });

  /**
   * Given an older save, with objectives and no mandate, and the board's final warning on record
   * When the card is drawn
   * Then it says what the board blames too: the dashboard's alert leads here for it
   */
  it("says what the board blames on an older save with no mandate", () => {
    draw(null, {
      standing: standing({
        warning: "final_warning",
        warning_cause: "finances",
        objectives: "demands",
      }),
      objectives: [
        {
          id: "obj1",
          description: "Finish in the top half",
          target: 10,
          objective_type: "LeaguePosition",
          met: false,
        },
      ],
    });

    expect(screen.getByText("The board blames the club's finances.")).toBeInTheDocument();
    expect(screen.getByText("Finish in the top half")).toBeInTheDocument();
  });

  /**
   * Given a season set from a mandate whose target is met (place and points rows met) and whose
   *       wage budget is overspent, the backend counting the target alone, one of one, with the
   *       wage budget apart and not kept
   * When the card is drawn
   * Then the wage budget is its own line, said in words, beside the board's satisfaction and not
   *      among the target's rows (maintainer ruling, 23 Dec)
   */
  it("shows the wage budget apart from the season target's count", () => {
    const row = (id: string, objective_type: BoardObjective["objective_type"], met: boolean) => ({
      id,
      description: id,
      target: 1,
      objective_type,
      met,
    });
    draw(expectation(), {
      standing: standing({ demands: { met: 1, total: 1, wage_budget_kept: false } }),
      objectives: [
        row("obj_position", "LeaguePosition", true),
        row("obj_points", "LeaguePoints", true),
        row("obj_finance", "FinancialStability", false),
      ],
    });

    expect(screen.getByText("Board satisfaction: 40%")).toBeInTheDocument();
    expect(screen.getByText("Wage budget overspent")).toBeInTheDocument();
    expect(screen.queryByText("obj_finance")).not.toBeInTheDocument();
  });

  /**
   * Given a season set from a mandate of 5th or 52 points, its objectives a place row, a points
   *       row, a wins milestone and the wage budget, the backend counting the target as one demand
   * When the card is drawn
   * Then the target line is the one demand: the place and points rows are not drawn again as two
   *      more, there is no one-of-one count beside the verdict, only the board's satisfaction, and
   *      the wins are a note that says they are not judged, with no "In Progress" badge (14 Dec
   *      ruling: place and points are one demand, wins are not judged)
   */
  it("draws a mandate's target once, with its wins as a milestone and not a demand", () => {
    const row = (
      id: string,
      objective_type: BoardObjective["objective_type"],
      description: string,
    ) => ({
      id,
      description,
      target: 15,
      objective_type,
      met: false,
    });
    draw(expectation(), {
      standing: standing({ demands: { met: 0, total: 1, wage_budget_kept: true } }),
      objectives: [
        row("obj_position", "LeaguePosition", "Finish in the top 5"),
        row("obj_points", "LeaguePoints", "Reach at least 52 league points"),
        row("obj_wins", "Wins", "Milestone: 15 league wins"),
        row("obj_finance", "FinancialStability", "Keep wage spending within budget"),
      ],
    });

    expect(screen.getByText("Target: 5th or better, or 52 points")).toBeInTheDocument();
    expect(screen.queryByText("Finish in the top 5")).not.toBeInTheDocument();
    expect(screen.queryByText("Reach at least 52 league points")).not.toBeInTheDocument();
    expect(screen.getByText("Hoped for, not judged: 15 league wins")).toBeInTheDocument();
    expect(screen.queryByText("Milestone: 15 league wins")).not.toBeInTheDocument();
    expect(screen.queryByText("In Progress")).not.toBeInTheDocument();
    expect(screen.queryByText(/objectives met/)).not.toBeInTheDocument();
    expect(screen.getByText("Board satisfaction: 40%")).toBeInTheDocument();
  });

  /**
   * Given a mandate season whose wage budget is kept
   * When the card is drawn
   * Then its line says so
   */
  it("says when the wage budget is kept", () => {
    draw(expectation(), {
      standing: standing({ demands: { met: 0, total: 1, wage_budget_kept: true } }),
    });

    expect(screen.getByText("Wage budget kept")).toBeInTheDocument();
  });

  /**
   * Given an older save whose objectives count the wage budget as one of their demands
   * When the card is drawn
   * Then the wage budget stays a row like the others, there is no line apart, and the count of
   *      its demands stays beside the board's satisfaction
   */
  it("keeps an older save's wage budget among its rows", () => {
    draw(null, {
      standing: standing({ objectives: "demands" }),
      objectives: [
        {
          id: "obj_finance",
          description: "Keep the wages in budget",
          target: 100,
          objective_type: "FinancialStability",
          met: false,
        },
      ],
    });

    expect(screen.getByText("Keep the wages in budget")).toBeInTheDocument();
    expect(screen.queryByText(/^Wage budget/)).not.toBeInTheDocument();
    expect(screen.getByText("0/1 objectives met — Board satisfaction: 40%")).toBeInTheDocument();
  });

  /**
   * Given an older save: objectives and no mandate
   * When the card is drawn
   * Then it still lists the objectives, as before; with neither there is no card
   */
  it("keeps an older save's objectives and draws nothing without either", () => {
    const objective: BoardObjective = {
      id: "obj1",
      description: "Finish in the top half",
      target: 10,
      objective_type: "LeaguePosition",
      met: false,
    };
    const { unmount } = draw(null, {
      standing: standing({ objectives: "demands" }),
      objectives: [objective],
    });
    expect(screen.getByText("Finish in the top half")).toBeInTheDocument();
    expect(screen.queryByText(/^Target:/)).not.toBeInTheDocument();
    unmount();

    const { container } = draw(null);
    expect(container).toBeEmptyDOMElement();
  });
});
