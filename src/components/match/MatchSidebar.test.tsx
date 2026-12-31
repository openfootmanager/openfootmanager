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
      showSubPanel={false}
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
