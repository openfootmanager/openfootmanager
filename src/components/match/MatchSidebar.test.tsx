import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { makeSnapshot } from "./matchScreenFixtures";
import { MatchSidebar } from "./MatchSidebar";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key }),
}));

/** Given different setups, when managing away, then only the away choices are pressed. */
it("highlights the managed side's formation and play style", () => {
  const snapshot = makeSnapshot();
  snapshot.away_team.formation = "3-5-2";
  snapshot.away_team.play_style = "Attacking";
  render(
    <MatchSidebar
      snapshot={snapshot}
      userSide="Away"
      isSpectator={false}
      importantEvents={[]}
      homeTeam={{ name: "Alpha FC", short_name: "ALP" }}
      awayTeam={{ name: "Beta FC", short_name: "BET" }}
      pace="normal"
      isRunning
      transitioning={false}
      isFinished={false}
      held={false}
      pauseRef={{ current: null }}
      subsClosed={false}
      onTogglePause={vi.fn()}
      onSelectPace={vi.fn()}
      onStep={vi.fn()}
      onToggleSubPanel={vi.fn()}
      onFormationChange={vi.fn()}
      onPlayStyleChange={vi.fn()}
      shapeFailure={null}
    />,
  );
  for (const name of ["3-5-2", "common.playStyles.Attacking"]) {
    expect(screen.getByRole("button", { name, pressed: true })).toHaveClass(
      "forced-colors:bg-[Highlight]",
    );
  }
  for (const name of ["4-4-2", "common.playStyles.Balanced"]) {
    expect(screen.getByRole("button", { name, pressed: false })).toHaveClass(
      "forced-colors:bg-[ButtonFace]",
    );
  }
});

/** Given a match abandoned by the away side, when key events are listed, then that is one of them. */
it("lists that the match was abandoned among the key events", () => {
  render(
    <MatchSidebar
      snapshot={makeSnapshot()}
      userSide={null}
      isSpectator
      importantEvents={[
        {
          minute: 71,
          event_type: "MatchAbandoned",
          side: "Away",
          zone: "Midfield",
          player_id: null,
          secondary_player_id: null,
        },
      ]}
      homeTeam={{ name: "Alpha FC", short_name: "ALP" }}
      awayTeam={{ name: "Beta FC", short_name: "BET" }}
      pace="normal"
      isRunning={false}
      transitioning
      isFinished
      held={false}
      pauseRef={{ current: null }}
      subsClosed={false}
      onTogglePause={vi.fn()}
      onSelectPace={vi.fn()}
      onStep={vi.fn()}
      onToggleSubPanel={vi.fn()}
      onFormationChange={vi.fn()}
      onPlayStyleChange={vi.fn()}
      shapeFailure={null}
    />,
  );

  const list = screen.getByRole("region", { name: "match.keyEvents" });
  expect(list).toHaveTextContent("71'match.eventTypes.MatchAbandonedBET");
});
