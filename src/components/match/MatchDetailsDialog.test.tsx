import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { changeAppLanguage, i18nReady } from "../../i18n";
import { createPlayer } from "../../test-utils/factories";
import { matchReport, namedReport, retiredName } from "../../test-utils/matchReport";
import MatchDetailsDialog from "./MatchDetailsDialog";

beforeAll(async () => {
  await i18nReady;
  await changeAppLanguage("en");
});

const stats = {
  possession_pct: 50,
  shots: 2,
  shots_on_target: 0,
  fouls: 5,
  corners: 1,
  yellow_cards: 0,
  red_cards: 0,
};

const match = {
  homeName: "Atlas",
  awayName: "Rovers",
  homeId: "a",
  awayId: "b",
  result: { home_goals: 0, away_goals: 0 },
};

/** Given a report without events, when it opens, then it still shows statistics and no goals. */
it("shows a quiet match with its score and statistics", () => {
  const close = vi.fn();
  render(
    <MatchDetailsDialog
      match={match}
      teams={[]}
      players={[]}
      report={namedReport({
        total_minutes: 90,
        events: [],
        home_stats: stats,
        away_stats: stats,
      })}
      onClose={close}
    />,
  );

  const dialog = screen.getByRole("dialog", { name: "Match Details" });
  expect(dialog).toHaveTextContent("Atlas 0 – 0 Rovers");
  expect(dialog).toHaveTextContent("A quiet match.");
  expect(dialog).toHaveTextContent("No goals scored.");
  expect(within(dialog).getByRole("heading", { name: "Quick Stats" })).toBeInTheDocument();
  fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
  expect(close).toHaveBeenCalledOnce();
});

/** The report's list of events, which names players on its own: the scorers' panel does too. */
function eventList(): HTMLElement {
  const panel = screen.getByRole("heading", { name: "Match Events" }).parentElement;
  if (!panel) throw new Error("the heading stands in its panel");
  return panel;
}

/**
 * Given a goal by a player who has since retired, whose name only the report still has
 * When the match is opened
 * Then the goal in the list of events names him.
 */
it("names a retired scorer in the list of events", () => {
  render(
    <MatchDetailsDialog
      match={{ ...match, result: { home_goals: 1, away_goals: 0 } }}
      teams={[]}
      players={[]}
      report={matchReport("gone", { gone: retiredName("Zico") })}
      onClose={vi.fn()}
    />,
  );

  expect(within(eventList()).getByText("Zico (assist: Unknown)")).toBeInTheDocument();
});

/**
 * Given a substitution in which the player who came on and the one who went off have both retired
 * When the match is opened
 * Then the line names both, each in his place.
 */
it("names retired players in a substitution", () => {
  render(
    <MatchDetailsDialog
      match={match}
      teams={[]}
      players={[]}
      report={namedReport(
        {
          total_minutes: 90,
          events: [
            {
              minute: 70,
              event_type: "Substitution",
              side: "Home",
              player_id: "on",
              secondary_player_id: "off",
            },
          ],
          home_stats: stats,
          away_stats: stats,
        },
        { on: retiredName("Zico"), off: retiredName("Falcao") },
      )}
      onClose={vi.fn()}
    />,
  );

  expect(within(eventList()).getByText("Zico for Falcao")).toBeInTheDocument();
});

/** Given missing names, when events are shown, then neither role nor the scorer exposes an id. */
it("labels unknown scorers and substitutes without showing their ids", () => {
  const goal = {
    minute: 43,
    event_type: "PenaltyGoal",
    side: "Home" as const,
    player_id: "gone",
    secondary_player_id: null,
  };
  render(
    <MatchDetailsDialog
      match={{ ...match, result: { home_goals: 1, away_goals: 0 } }}
      teams={[]}
      players={[]}
      report={namedReport({
        total_minutes: 91,
        home_stats: stats,
        away_stats: stats,
        events: [
          goal,
          { ...goal, event_type: "Substitution", player_id: null, secondary_player_id: "old" },
        ],
      })}
      onClose={vi.fn()}
    />,
  );

  const dialog = screen.getByRole("dialog", { name: "Match Details" });
  expect(dialog).toHaveTextContent("Unknown (Penalty Goal)");
  expect(dialog).toHaveTextContent("Unknown for Unknown");
  expect(dialog).toHaveTextContent("Unknown 43'");
  expect(dialog).not.toHaveTextContent(/gone|old/);
});

/** Given a blank match name, when a goal opens, then the player's full name identifies him. */
it("uses the full name for a scorer with a blank match name", () => {
  render(
    <MatchDetailsDialog
      match={{ ...match, result: { home_goals: 1, away_goals: 0 } }}
      teams={[]}
      players={[createPlayer({ match_name: "   ", full_name: "Paulo Luz" })]}
      report={matchReport()}
      onClose={vi.fn()}
    />,
  );

  const dialog = screen.getByRole("dialog", { name: "Match Details" });
  expect(dialog).toHaveTextContent("Paulo Luz (assist: Unknown)");
  expect(dialog).toHaveTextContent("Paulo Luz 14'");
});

/**
 * Given the report of a match abandoned because its away side ran out of players
 * When it opens
 * Then it says why the match ended, and the event is not put down to an unknown player
 */
it("says why an abandoned match ended", () => {
  render(
    <MatchDetailsDialog
      match={{ ...match, result: { home_goals: 3, away_goals: 0 } }}
      teams={[]}
      players={[]}
      report={namedReport({
        total_minutes: 71,
        home_stats: stats,
        away_stats: stats,
        events: [
          {
            minute: 71,
            event_type: "MatchAbandoned",
            side: "Away",
            player_id: null,
            secondary_player_id: null,
          },
        ],
      })}
      onClose={vi.fn()}
    />,
  );

  const dialog = screen.getByRole("dialog", { name: "Match Details" });
  expect(dialog).toHaveTextContent("Rovers had fewer than seven players left on the pitch");
  expect(dialog).toHaveTextContent("the win goes to Atlas");
  expect(within(dialog).getByText("Match Abandoned")).toBeInTheDocument();
  expect(dialog).not.toHaveTextContent("Unknown");
});
