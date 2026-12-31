import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { changeAppLanguage, i18nReady } from "../../i18n";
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
      report={{ total_minutes: 90, events: [], home_stats: stats, away_stats: stats }}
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
