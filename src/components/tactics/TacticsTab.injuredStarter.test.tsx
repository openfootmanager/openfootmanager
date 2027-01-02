import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import TacticsTab from "./TacticsTab";
import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import { i18nReady } from "../../i18n";
import { lineupOf } from "../../test-utils/slotPositionLineup";
import type { GameStateData } from "../../store/gameStore";
import { familiarityState, makeGameState } from "../../test-utils/tacticsTabFixtures";

vi.mock("../../hooks/useFamiliarity", async () => {
  const { cannedFamiliarityModule } = await import("../../test-utils/familiarity");
  const { familiarityState } = await import("../../test-utils/tacticsTabFixtures");
  return cannedFamiliarityModule(
    (playerId) => familiarityState.players.get(playerId),
    () => familiarityState.arrived,
  );
});

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockedInvoke = vi.mocked(invoke);
const KEEP = { name: "Keep this lineup" };

/**
 * An injured starter keeps his place in the saved eleven while the match fields somebody else for
 * him. The screen shows the second, and Continue stops on the first.
 */
describe("TacticsTab with an injured starter", () => {
  beforeAll(async () => {
    await i18nReady;
  });

  beforeEach(() => {
    localStorage.clear();
    resetTacticsLineupCache();
    mockedInvoke.mockReset();
    familiarityState.arrived = true;
  });

  /**
   * The club with `injured` out, its match fielding `fielded` until an eleven is saved, and a parent
   * that keeps the game the backend answers. `refuse` makes the save fail.
   */
  function renderClub({
    injured,
    cover,
    refuse = false,
  }: {
    injured: string[];
    cover: Record<string, string>;
    refuse?: boolean;
  }) {
    const game = makeGameState();
    for (const player of game.players) {
      if (injured.includes(player.id)) player.injury = { name: "Sprain", days_remaining: 12 };
    }
    const club = game.teams[0];
    const saved = [...club.starting_xi_ids];
    const fielded = saved.map((id) => cover[id] ?? id);
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "get_squad") return game.players.filter((p) => p.team_id === club.id);
      if (command === "get_tactics_lineup") return lineupOf(fielded);
      if (command === "set_starting_xi") {
        if (refuse) throw "be.error.startingXiPlayerNotEligible";
        club.starting_xi_ids = (args as { playerIds: string[] }).playerIds;
      }
      return structuredClone(game);
    });
    const opening = structuredClone(game);
    function Parent() {
      const [current, setCurrent] = useState<GameStateData>(opening);
      return (
        <>
          <h2 data-page-title tabIndex={-1}>
            Tactics
          </h2>
          <TacticsTab gameState={current} onSelectPlayer={vi.fn()} onGameUpdate={setCurrent} />
        </>
      );
    }
    render(<Parent />);
    return { fielded };
  }

  /**
   * Given a saved starter who is injured, and a match that fields a substitute for him
   * When the manager opens Tactics and keeps the lineup shown
   * Then the notice names both men, the eleven shown is the one saved, and the notice goes.
   */
  it("names the injured starter and his cover, and saves the eleven shown", async () => {
    const { fielded } = renderClub({ injured: ["d2"], cover: { d2: "d5" } });

    const notice = await screen.findByText(/still in your saved lineup/);
    expect(notice).toHaveTextContent("D2");
    expect(notice).toHaveTextContent("Bench DEF");
    await userEvent.click(screen.getByRole("button", KEEP));

    expect(mockedInvoke).toHaveBeenCalledWith("set_starting_xi", {
      careerToken: 0,
      playerIds: fielded,
    });
    await waitFor(() => expect(screen.queryByRole("button", KEEP)).not.toBeInTheDocument());
  });

  /**
   * Given the same club, and a backend that refuses the save
   * When the manager keeps the lineup shown
   * Then the refusal is shown and the notice stays, since the saved eleven still names him.
   */
  it("keeps the notice when the save is refused", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    renderClub({ injured: ["d2"], cover: { d2: "d5" }, refuse: true });

    await userEvent.click(await screen.findByRole("button", KEEP));

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(screen.getByRole("button", KEEP)).toBeInTheDocument();
  });

  /**
   * Given the page before the side the match fields has arrived
   * When it arrives with a substitute for an injured starter
   * Then the words go into a region that was already there, which is what makes them announced.
   */
  it("announces the notice in a region that was there before it", async () => {
    renderClub({ injured: ["d2"], cover: { d2: "d5" } });
    const before = screen.getAllByRole("status");

    const notice = await screen.findByText(/still in your saved lineup/);

    expect(before).toContain(notice);
  });

  /**
   * Given a manager on the keyboard, with the focus on the notice's button
   * When the lineup shown is saved and the button goes away
   * Then it says so, and the focus is on the page's heading rather than lost.
   */
  it("says it is saved and moves the focus to the page's heading", async () => {
    renderClub({ injured: ["d2"], cover: { d2: "d5" } });
    (await screen.findByRole("button", KEEP)).focus();

    await userEvent.keyboard("{Enter}");

    await waitFor(() => expect(screen.getByRole("heading", { name: "Tactics" })).toHaveFocus());
    expect(screen.queryByRole("button", KEEP)).not.toBeInTheDocument();
    expect(screen.getAllByRole("status").map((region) => region.textContent)).toContain("Saved");
  });

  /**
   * Given the same manager, and a backend that refuses the save
   * When the button comes back
   * Then it has the focus again, to try once more.
   */
  it("gives the focus back to the button when the save is refused", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    renderClub({ injured: ["d2"], cover: { d2: "d5" }, refuse: true });
    (await screen.findByRole("button", KEEP)).focus();

    await userEvent.keyboard("{Enter}");

    await screen.findByRole("alert");
    await waitFor(() => expect(screen.getByRole("button", KEEP)).toHaveFocus());
  });

  /**
   * Given an injury to a man who is not a starter, and one to a starter the match still fields
   *       because nobody fit is left
   * When Tactics has loaded
   * Then there is no notice: keeping the eleven shown would change nothing.
   */
  it.each([
    ["is not a starter", ["d5"]],
    ["plays through it", ["d2"]],
  ])("says nothing about an injured man who %s", async (_case, injured) => {
    renderClub({ injured, cover: {} });

    await waitFor(() =>
      expect(screen.queryByText(/The squad is still loading/)).not.toBeInTheDocument(),
    );
    expect(screen.queryByRole("button", KEEP)).not.toBeInTheDocument();
  });
});
