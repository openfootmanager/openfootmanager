import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";

import { i18nReady } from "../../i18n";
import { ThemeProvider } from "../../context/ThemeContext";
import HalfTimeBreak from "./HalfTimeBreak";
import { emptyTeamStats } from "../../test-utils/teamStats";
import { makeGameState, makeSnapshot } from "./matchScreenFixtures";
import type { MatchEvent } from "./types";

beforeAll(async () => {
  await i18nReady;
});

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const invokeMock = vi.mocked(invoke);

Object.defineProperty(window, "matchMedia", {
  writable: true,
  value: vi.fn().mockImplementation((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })),
});

vi.mock("../../hooks/useMoraleBands", () => ({
  useMoraleBands: () => ({ 58: { label_key: "tactics.moraleLevels.poor", tone: "low" } }),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => {} },
  useTranslation: () => ({ t: (key: string) => key }),
}));

const awayGoal: MatchEvent = {
  minute: 31,
  event_type: "Goal",
  side: "Away",
  zone: "Midfield",
  player_id: null,
  secondary_player_id: null,
};

describe("HalfTimeBreak", () => {
  /**
   * Given an away club called Beta FC whose short name is BTA, not its name's first three letters
   * When the half-time break lists a first-half goal of the away side
   * Then the event row is badged with the club's short name, as the score header shows it.
   */
  it("badges a first-half event with its club's short name", () => {
    const snapshot = makeSnapshot();
    const gameState = makeGameState();
    gameState.teams = gameState.teams.map((team) =>
      team.id === snapshot.away_team.id ? { ...team, short_name: "BTA" } : team,
    );

    render(
      <ThemeProvider>
        <HalfTimeBreak
          snapshot={snapshot}
          gameState={gameState}
          userSide="Home"
          isSpectator
          importantEvents={[awayGoal]}
          onResume={() => {}}
          onUpdateSnapshot={() => {}}
        />
      </ThemeProvider>,
    );

    // The score header also shows the short name (in the crest), so read the first-half card alone.
    const eventsCard = screen.getByText("match.firstHalfEvents").parentElement as HTMLElement;
    expect(within(eventsCard).getByText("BTA")).toBeInTheDocument();
  });

  /**
   * Given a first half in which the home side had 7 shots (3 on target) and the away side 2
   * When the half-time break is drawn
   * Then a first-half summary card shows each side's figures from the engine, without penalties.
   */
  it("shows the first half's figures from the engine in a summary card", () => {
    const snapshot = makeSnapshot();
    snapshot.home_stats = { ...emptyTeamStats(), shots: 7, shots_on_target: 3, corners: 4 };
    snapshot.away_stats = { ...emptyTeamStats(), shots: 2, shots_on_target: 1, penalties: 2 };

    render(
      <ThemeProvider>
        <HalfTimeBreak
          snapshot={snapshot}
          gameState={makeGameState()}
          userSide="Home"
          isSpectator
          importantEvents={[]}
          onResume={() => {}}
          onUpdateSnapshot={() => {}}
        />
      </ThemeProvider>,
    );

    const card = screen.getByText("match.firstHalfSummary").parentElement as HTMLElement;
    const row = (label: string) => within(card).getByText(label).parentElement as HTMLElement;
    expect(row("match.shots")).toHaveTextContent(/7.*match\.shots.*2/);
    expect(row("match.shotsOnTarget")).toHaveTextContent(/3.*match\.shotsOnTarget.*1/);
    expect(row("match.corners")).toHaveTextContent(/4.*match\.corners.*0/);
    expect(within(card).queryByText(/penalt/i)).toBeNull();
  });

  /**
   * Given the interval of extra time, where the figures are the match's running totals
   * When the half-time page is drawn
   * Then the card is not called "First half": it says the match so far.
   */
  it("calls the summary the match so far at the extra-time interval", () => {
    const snapshot = { ...makeSnapshot(), phase: "ExtraTimeHalfTime" };

    render(
      <ThemeProvider>
        <HalfTimeBreak
          snapshot={snapshot}
          gameState={makeGameState()}
          userSide="Home"
          isSpectator
          importantEvents={[]}
          onResume={() => {}}
          onUpdateSnapshot={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getByText("match.matchSoFar")).toBeInTheDocument();
    expect(screen.queryByText("match.firstHalfSummary")).not.toBeInTheDocument();
  });

  describe("the substitutions", () => {
    beforeEach(() => {
      invokeMock.mockReset();
      invokeMock.mockResolvedValue({ players: {} });
    });

    /**
     * Given the manager at half time
     * When they press Make a substitution
     * Then the new substitutions dialog opens (the same one as in play) and reads the live status.
     */
    it("opens the same substitutions dialog as the live match", () => {
      render(
        <ThemeProvider>
          <HalfTimeBreak
            snapshot={makeSnapshot()}
            gameState={makeGameState()}
            userSide="Home"
            isSpectator={false}
            importantEvents={[]}
            onResume={() => {}}
            onUpdateSnapshot={() => {}}
          />
        </ThemeProvider>,
      );

      fireEvent.click(screen.getByRole("button", { name: "match.makeSubstitution" }));

      expect(screen.getByRole("dialog", { name: "match.substitutions" })).toBeInTheDocument();
      expect(screen.getByRole("group", { name: "substitutions.onThePitch" })).toBeInTheDocument();
      expect(invokeMock).toHaveBeenCalledWith("get_live_player_status");
    });

    /**
     * Given half time with a substitute on the bench and the engine taking a swap
     * When the manager stages the swap in the dialog and confirms it
     * Then the engine is sent the substitution and the half-time screen is handed the snapshot it
     *      answers, so the page shows the new eleven.
     */
    it("hands the page the snapshot of a confirmed substitution", async () => {
      const snapshot = makeSnapshot();
      snapshot.home_bench = [{ ...snapshot.home_team.players[0], id: "b1", name: "Barbosa" }];
      const answered = { ...snapshot, current_minute: 46 };
      invokeMock.mockImplementation(async (command: string) => {
        if (command === "apply_match_command") return answered;
        if (command === "get_roles_after_substitutions") return ["Standard"];
        return { players: {} };
      });
      const onUpdateSnapshot = vi.fn();
      render(
        <ThemeProvider>
          <HalfTimeBreak
            snapshot={snapshot}
            gameState={makeGameState()}
            userSide="Home"
            isSpectator={false}
            importantEvents={[]}
            onResume={() => {}}
            onUpdateSnapshot={onUpdateSnapshot}
          />
        </ThemeProvider>,
      );
      fireEvent.click(screen.getByRole("button", { name: "match.makeSubstitution" }));

      fireEvent.click(
        within(screen.getByRole("group", { name: "substitutions.onThePitch" })).getByRole(
          "button",
          {
            name: /Alice/,
          },
        ),
      );
      fireEvent.click(
        within(screen.getByRole("group", { name: "match.bench" })).getByRole("button", {
          name: /Barbosa/,
        }),
      );
      fireEvent.click(screen.getByRole("button", { name: /substitutions\.confirmCount/ }));

      await waitFor(() => expect(onUpdateSnapshot).toHaveBeenCalledWith(answered));
      expect(invokeMock).toHaveBeenCalledWith(
        "apply_match_command",
        expect.objectContaining({
          command: { Substitute: { side: "Home", player_off_id: "p1", player_on_id: "b1" } },
        }),
      );
    });
  });

  describe("the formation", () => {
    beforeEach(() => {
      invokeMock.mockReset();
    });

    /**
     * Given the engine refusing a formation change at half time
     * When the manager picks another formation
     * Then the refusal is shown as text next to the formation choices.
     */
    it("shows a refused formation change", async () => {
      vi.spyOn(console, "error").mockImplementation(() => {});
      invokeMock.mockRejectedValue("be.error.noActiveLiveMatch");
      render(
        <ThemeProvider>
          <HalfTimeBreak
            snapshot={makeSnapshot()}
            gameState={makeGameState()}
            userSide="Home"
            isSpectator={false}
            importantEvents={[]}
            onResume={() => {}}
            onUpdateSnapshot={() => {}}
          />
        </ThemeProvider>,
      );

      fireEvent.click(screen.getByRole("button", { name: "4-3-3" }));

      expect(await screen.findByRole("alert")).toHaveTextContent("match.shapeNotChanged");
    });
  });

  describe("the team talk", () => {
    beforeEach(() => {
      invokeMock.mockReset();
    });

    function renderAsManager() {
      render(
        <ThemeProvider>
          <HalfTimeBreak
            snapshot={makeSnapshot()}
            gameState={makeGameState()}
            userSide="Home"
            isSpectator={false}
            importantEvents={[]}
            onResume={() => {}}
            onUpdateSnapshot={() => {}}
          />
        </ThemeProvider>,
      );
    }

    async function chooseAndDeliverATalk() {
      const choices = screen.getAllByRole("button", { name: /match\.teamTalkOptions\..*\.label/ });
      fireEvent.click(choices[0]);
      fireEvent.click(screen.getByRole("button", { name: "match.deliverTeamTalk" }));
    }

    /**
     * Given the manager at half time, and a backend that refuses the talk (the career changed)
     * When they deliver a talk
     * Then the failure is shown, the talk is not marked delivered, and the choices stay so they
     * can try again: no morale was applied, so hiding the choices would lose the chance to talk.
     */
    it("keeps the choices and says so when the talk is refused", async () => {
      await i18nReady;
      invokeMock.mockRejectedValue("be.error.careerChanged");
      renderAsManager();

      await chooseAndDeliverATalk();

      expect(await screen.findByRole("alert")).toHaveTextContent(
        "The career changed before this could be saved.",
      );
      expect(screen.queryByText("match.delivered")).toBeNull();
      expect(screen.getByRole("button", { name: "match.deliverTeamTalk" })).toBeInTheDocument();
    });

    /** Given half-time, when a tone is refused, then its translated reason is shown and delivery stays available. */
    it("shows the reason for refusing the half time tone", async () => {
      await i18nReady;
      invokeMock.mockRejectedValueOnce("be.error.teamTalk.unknownTone");
      renderAsManager();
      await chooseAndDeliverATalk();
      expect(await screen.findByRole("alert")).toHaveTextContent("Unknown team talk tone");
      expect(screen.getByRole("button", { name: "match.deliverTeamTalk" })).toBeEnabled();
    });

    /**
     * Given the manager at half time whose first talk failed for a passing reason
     * When they deliver a talk a second time and the backend applies it
     * Then it is marked delivered with the morale change, and the earlier failure is gone.
     */
    it("lets a failed talk be delivered on a second try", async () => {
      invokeMock
        .mockRejectedValueOnce(new Error("backend unavailable"))
        .mockResolvedValueOnce([
          { player_id: "p1", player_name: "Pat Player", old_morale: 50, new_morale: 58, delta: 8 },
        ]);
      renderAsManager();

      await chooseAndDeliverATalk();
      expect(await screen.findByRole("alert")).toHaveTextContent("match.teamTalkFailed");
      fireEvent.click(screen.getByRole("button", { name: "match.deliverTeamTalk" }));

      await waitFor(() => expect(screen.getByText("match.delivered")).toBeInTheDocument());
      expect(screen.getByText("Pat Player")).toBeInTheDocument();
      expect(screen.queryByRole("alert")).toBeNull();
      expect(invokeMock).toHaveBeenCalledTimes(2);
    });

    /**
     * Given the manager at half time and a backend that applies the talk
     * When they deliver a talk
     * Then it is marked delivered with each player's morale change, and no failure is shown.
     */
    it("marks the talk delivered and lists the morale changes when it works", async () => {
      invokeMock.mockResolvedValue([
        { player_id: "p1", player_name: "Pat Player", old_morale: 50, new_morale: 58, delta: 8 },
      ]);
      renderAsManager();

      await chooseAndDeliverATalk();

      await waitFor(() => expect(screen.getByText("match.delivered")).toBeInTheDocument());
      expect(screen.getByText("Pat Player")).toBeInTheDocument();
      expect(screen.getByText("+8")).toBeInTheDocument();
      expect(screen.getByText("58")).toBeInTheDocument();
      const level = screen.getByTitle("common.morale · 58 · Poor");
      expect(level.closest('[class~="@container/morale"]')).toBeInTheDocument();
      expect(level).toHaveClass("text-tone-low");
      expect(level.parentElement?.querySelector(".bg-tone-low-solid")).toBeInTheDocument();
      expect(invokeMock).toHaveBeenCalledWith(
        "apply_team_talk",
        expect.objectContaining({ tone: "calm" }),
      );
      // The backend reads the score; a screen that sent its own context would be asking to choose it.
      expect(invokeMock.mock.calls[invokeMock.mock.calls.length - 1]?.[1]).not.toHaveProperty(
        "context",
      );
      expect(screen.queryByRole("alert")).toBeNull();
      expect(screen.queryByRole("button", { name: "match.deliverTeamTalk" })).toBeNull();
    });
  });
});
