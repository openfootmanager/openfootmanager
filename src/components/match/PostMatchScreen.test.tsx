import { invoke } from "@tauri-apps/api/core";
import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import PostMatchScreen, { computeGoalSources } from "./PostMatchScreen";
import { makeGameState, makeSnapshot } from "./matchScreenFixtures";
import type { MatchEvent } from "./types";
import { ThemeProvider } from "../../context/ThemeContext";

beforeAll(async () => {
  await i18nReady;
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

Object.defineProperty(window, "matchMedia", {
  writable: true,
  value: vi.fn().mockImplementation((query: string) => ({
    matches: query === "(prefers-color-scheme: dark)",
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
  useMoraleBands: () => ({ 82: { label_key: "tactics.moraleLevels.poor", tone: "low" } }),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "schedule.matchday") {
        return `Matchday ${params?.number}`;
      }
      if (key === "match.otherMatches") {
        return "Other Matches";
      }
      if (key === "match.otherMatchesToday") {
        return "Other Matches Today";
      }
      if (key === "match.otherMatchesUnavailable") {
        return "Other match context unavailable for this fixture yet.";
      }
      if (key === "match.viewDetails") {
        return "View details";
      }
      if (key === "match.matchDetails") {
        return "Match Details";
      }
      if (key === "common.close") {
        return "Close";
      }
      if (key === "match.roundSummaryUnavailable") {
        return "Round summary unavailable.";
      }
      if (key === "match.roundSummary") {
        return "Round Summary";
      }
      if (key === "home.leagueTable") {
        return "League Table";
      }
      if (key === "home.topScorers") {
        return "Top Scorers";
      }
      if (key === "home.noGoals") {
        return "No goals scored yet.";
      }
      if (key === "common.none") {
        return "None";
      }
      if (params?.team) {
        return `${key}:${params.team}`;
      }
      return key;
    },
  }),
}));

describe("PostMatchScreen", (): void => {
  /** Given a completed match, when a tone is refused, then the manager sees the reason and can retry. */
  it("shows the reason for refusing the post match tone", async () => {
    await i18nReady;
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={vi.fn()}
          onFinish={vi.fn()}
        />
      </ThemeProvider>,
    );
    vi.mocked(invoke).mockRejectedValueOnce("be.error.teamTalk.unknownTone");
    fireEvent.click(screen.getByRole("button", { name: /match\.teamTalkOptions\.calm\.label/ }));
    fireEvent.click(screen.getByRole("button", { name: "match.deliverTeamTalk" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Unknown team talk tone");
    expect(screen.getByRole("button", { name: "match.deliverTeamTalk" })).toBeEnabled();
  });

  it("renders the Team Talk tab by default for a manager", (): void => {
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getAllByText("match.postMatchTeamTalk").length).toBeGreaterThan(0);
    expect(screen.getByText("match.matchReport")).toBeInTheDocument();
    expect(screen.getByText("match.playerRatings")).toBeInTheDocument();
  });

  /**
   * Given a finished match whose snapshot carries the engine's ratings, one player unrated
   * When the ratings panel renders
   * Then it shows the engine's marks, titles them ratings, and shows a dash for the unrated player
   */
  it("shows the engine's ratings and a dash where the engine gave none", (): void => {
    const snapshot = {
      ...makeSnapshot(),
      player_ratings: { p1: 7.4 },
      events: [
        {
          minute: 30,
          event_type: "Goal",
          side: "Away" as const,
          zone: "x",
          player_id: "p2",
          secondary_player_id: null,
        },
      ],
    };
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={snapshot}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getAllByText(/^match\.ratings:/).length).toBeGreaterThan(0);
    expect(screen.queryByText(/^match\.performance/)).not.toBeInTheDocument();
    expect(screen.getAllByText("7.4").length).toBeGreaterThan(0);
    const bobRow = screen
      .getAllByText("Bob")
      .find((node) => node.previousElementSibling?.textContent === "–");
    expect(bobRow).toBeDefined();
  });

  /**
   * Given a starter substituted off before the engine's minutes threshold and an unused substitute
   * When the ratings panel renders
   * Then the starter is listed with a dash and the unused substitute is not listed
   */
  it("lists a player who was on the pitch but unrated, and hides one who never played", (): void => {
    const base = makeSnapshot();
    const benchPlayer = (id: string, name: string) => ({ ...base.home_team.players[0], id, name });
    const snapshot = {
      ...base,
      player_ratings: { p1: 7.0 },
      home_bench: [benchPlayer("early-off", "Early Off"), benchPlayer("unused", "Unused Sub")],
      substitutions: [
        { minute: 6, side: "Home" as const, player_off_id: "early-off", player_on_id: "p1" },
      ],
    };
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={snapshot}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    const earlyOffRow = screen
      .getAllByText("Early Off")
      .find((node) => node.previousElementSibling?.textContent === "–");
    expect(earlyOffRow).toBeDefined();
    expect(screen.queryByText("Unused Sub")).not.toBeInTheDocument();
  });

  it("switches to Match Report tab and shows scorers section", (): void => {
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    fireEvent.click(screen.getByText("match.matchReport"));

    expect(screen.getByText("match.scorers")).toBeInTheDocument();
    expect(screen.getByText("match.quickStats")).toBeInTheDocument();
  });

  /**
   * Given a match abandoned in minute 71 because the away side fell short
   * When the post-match screen opens
   * Then it says so where it would say full time, and the key events name what happened
   */
  it("says why an abandoned match ended", (): void => {
    const ending = { ...makeEvent("MatchAbandoned", "Away"), minute: 71, player_id: null };
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={{ ...makeSnapshot(), events: [ending] }}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[ending]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getByText("match.abandoned.oneShort:Beta FC")).toBeInTheDocument();
    expect(screen.queryByText("match.fullTime")).toBeNull();

    fireEvent.click(screen.getByRole("tab", { name: "match.matchReport" }));
    const eventsCard = screen.getByText("match.matchEvents").parentElement as HTMLElement;
    expect(within(eventsCard).getByText("match.eventTypes.MatchAbandoned")).toBeInTheDocument();
  });

  /**
   * Given an away club called Beta FC whose short name is BTA, not its name's first three letters
   * When the match report lists a key event of the away side
   * Then the event is badged with the club's short name, as the score header shows it.
   */
  it("badges a key event with its club's short name", (): void => {
    const snapshot = makeSnapshot();
    const gameState = makeGameState();
    gameState.teams = gameState.teams.map((team) =>
      team.id === snapshot.away_team.id ? { ...team, short_name: "BTA" } : team,
    );
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={snapshot}
          gameState={gameState}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[{ ...makeEvent("Goal", "Away"), minute: 37 }]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    fireEvent.click(screen.getByRole("tab", { name: "match.matchReport" }));

    // The score header also shows the short name (in the crest), so read the events card alone.
    const eventsCard = screen.getByText("match.matchEvents").parentElement as HTMLElement;
    expect(within(eventsCard).getByText("BTA")).toBeInTheDocument();
  });

  it("renders Match Report tab by default for a spectator", (): void => {
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide={null}
          userResult={null}
          isSpectator={true}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getByText("match.scorers")).toBeInTheDocument();
  });

  it("calls onContinue when manager clicks Continue", (): void => {
    const onContinue = vi.fn();
    const onFinish = vi.fn();
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={onContinue}
          onFinish={onFinish}
        />
      </ThemeProvider>,
    );

    fireEvent.click(screen.getByText("match.continue"));
    expect(onContinue).toHaveBeenCalledTimes(1);
    expect(onFinish).not.toHaveBeenCalled();
  });

  it("calls onFinish when spectator clicks Continue to Dashboard", (): void => {
    const onContinue = vi.fn();
    const onFinish = vi.fn();
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide={null}
          userResult={null}
          isSpectator={true}
          importantEvents={[]}
          onContinue={onContinue}
          onFinish={onFinish}
        />
      </ThemeProvider>,
    );

    fireEvent.click(screen.getByText("match.continueDashboard"));
    expect(onFinish).toHaveBeenCalledTimes(1);
    expect(onContinue).not.toHaveBeenCalled();
  });

  it("resolves a level score via the shootout and shows the pens score", (): void => {
    // Regression: shootout kicks used to be folded into the match score, so a
    // 1-1 tie won on penalties displayed as 5-4. The score stays level, and the
    // backend's answer says who won.
    const snapshot = {
      ...makeSnapshot(),
      home_score: 1,
      away_score: 1,
      penalty_shootout: {
        home_taken: 6,
        away_taken: 6,
        home_scored: 5,
        away_scored: 4,
        sudden_death: true,
      },
    };
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={snapshot}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getByText("match.victory")).toBeInTheDocument();
    expect(screen.queryByText("match.draw")).not.toBeInTheDocument();
    expect(screen.getByText(/match\.pen 5–4/)).toBeInTheDocument();
  });

  it("keeps a level score without a shootout as a draw", (): void => {
    const snapshot = {
      ...makeSnapshot(),
      home_score: 1,
      away_score: 1,
    };
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={snapshot}
          gameState={makeGameState()}
          userSide="Home"
          userResult="draw"
          isSpectator={false}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getByText("match.draw")).toBeInTheDocument();
    expect(screen.queryByText("match.victory")).not.toBeInTheDocument();
    expect(screen.queryByText(/match\.pen \d/)).not.toBeInTheDocument();
  });

  /**
   * Given a watched match between two other clubs, won 2-1 by the home side, so that the backend
   *       has no result to give for the user
   * When the post-match screen opens
   * Then its header takes no side: it is not coloured as the away side's defeat
   */
  it("takes no side in a match between two other clubs", (): void => {
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide={null}
          userResult={null}
          isSpectator={true}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getByRole("banner")).not.toHaveClass("from-red-100");
    expect(screen.getByRole("banner")).toHaveClass("from-gray-200");
    expect(screen.queryByText("match.defeat")).not.toBeInTheDocument();
  });

  it("shows a defeat verdict when the user loses the shootout", (): void => {
    const snapshot = {
      ...makeSnapshot(),
      home_score: 1,
      away_score: 1,
      penalty_shootout: {
        home_taken: 5,
        away_taken: 5,
        home_scored: 3,
        away_scored: 4,
        sudden_death: false,
      },
    };
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={snapshot}
          gameState={makeGameState()}
          userSide="Home"
          userResult="loss"
          isSpectator={false}
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    expect(screen.getByText("match.defeat")).toBeInTheDocument();
  });

  /**
   * Given a home side that had a shot saved, one wide and a penalty missed, which the backend
   *       counts as three shots
   * When the match report is read
   * Then the quick figures are the backend's, the ones the stats tab shows.
   */
  it("shows the backend's shots, fouls and corners, a missed penalty among the shots", (): void => {
    const snapshot = makeSnapshot();
    snapshot.events = ["ShotSaved", "ShotOffTarget", "PenaltyMiss"].map((type) =>
      makeEvent(type, "Home"),
    );
    snapshot.home_stats = { ...snapshot.home_stats, shots: 3, fouls: 7, corners: 5 };
    snapshot.away_stats = { ...snapshot.away_stats, shots: 1, fouls: 2, corners: 4 };
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={snapshot}
          gameState={makeGameState()}
          userSide={null}
          userResult={null}
          isSpectator
          importantEvents={[]}
          onContinue={() => {}}
          onFinish={() => {}}
        />
      </ThemeProvider>,
    );

    const figures = (label: string) => screen.getByText(label).parentElement?.textContent;
    expect(figures("match.shots")).toBe("3match.shots1");
    expect(figures("match.fouls")).toBe("7match.fouls2");
    expect(figures("match.corners")).toBe("5match.corners4");
  });

  /** Given a loss of eight points, when the talk is delivered, then the final score uses its own level. */
  it("grades post-match morale separately from the change", async () => {
    vi.mocked(invoke).mockImplementation(async (command) =>
      command === "apply_team_talk"
        ? [
            {
              player_id: "p1",
              player_name: "Pat Player",
              old_morale: 90,
              new_morale: 82,
              delta: -8,
            },
          ]
        : undefined,
    );
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={vi.fn()}
          onFinish={vi.fn()}
        />
      </ThemeProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: /match\.teamTalkOptions\.calm\.label/ }));
    fireEvent.click(screen.getByRole("button", { name: /match\.deliverTeamTalk/ }));
    const level = await screen.findByTitle("common.morale · 82 · Poor");
    expect(level.closest('[class~="@container/morale"]')).toBeInTheDocument();
    expect(level).toHaveClass("text-tone-low");
    expect(level.closest("tr")?.querySelector(".bg-tone-low-solid")).toBeInTheDocument();
    expect(screen.getByText("-8")).toBeInTheDocument();
    const table = level.closest("table") as HTMLTableElement;
    expect(table.tBodies[0].rows[0].cells).toHaveLength(table.tHead?.rows[0].cells.length ?? 0);
  });

  it("calls onFinish when manager clicks Skip", (): void => {
    const onContinue = vi.fn();
    const onFinish = vi.fn();
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={onContinue}
          onFinish={onFinish}
        />
      </ThemeProvider>,
    );

    fireEvent.click(screen.getByText("match.skip"));
    expect(onFinish).toHaveBeenCalledTimes(1);
    expect(onContinue).not.toHaveBeenCalled();
  });
});

describe("the tabs after a match", (): void => {
  const tab = (name: string) => screen.getByRole("tab", { name });

  /** The screen of a manager whose team played, with the focus on its first tab, the team talk. */
  async function openOnTeamTalk() {
    const user = userEvent.setup();
    render(
      <ThemeProvider>
        <PostMatchScreen
          snapshot={makeSnapshot()}
          gameState={makeGameState()}
          userSide="Home"
          userResult="win"
          isSpectator={false}
          importantEvents={[]}
          onContinue={vi.fn()}
          onFinish={vi.fn()}
        />
      </ThemeProvider>,
    );
    await user.click(tab("match.postMatchTeamTalk"));
    return user;
  }

  /**
   * Given the post-match screen with the focus on a tab
   * When the player presses the right arrow
   * Then the next tab opens, shows its panel and has the focus.
   */
  it("opens the next tab with the right arrow", async () => {
    const user = await openOnTeamTalk();

    await user.keyboard("{ArrowRight}");

    expect(tab("match.matchReport")).toHaveFocus();
    expect(tab("match.matchReport")).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel", { name: "match.matchReport" })).toBeVisible();
    expect(screen.getAllByRole("tabpanel")).toHaveLength(1);
  });

  /**
   * Given the post-match screen with the focus on the match report's tab
   * When the player presses the left arrow
   * Then the tab before it opens, shows its panel and has the focus.
   */
  it("opens the previous tab with the left arrow", async () => {
    const user = await openOnTeamTalk();
    await user.click(tab("match.matchReport"));

    await user.keyboard("{ArrowLeft}");

    expect(tab("match.postMatchTeamTalk")).toHaveFocus();
    expect(tab("match.postMatchTeamTalk")).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel", { name: "match.postMatchTeamTalk" })).toBeVisible();
  });

  /**
   * Given a tone picked for the team talk but not delivered
   * When the player looks at another tab and comes back
   * Then the tone is still picked.
   */
  it("keeps the picked tone while another tab is open", async () => {
    const user = await openOnTeamTalk();
    const tone = { name: /match\.teamTalkOptions\.calm\.label/ };
    await user.click(screen.getByRole("button", tone));

    await user.click(tab("match.playerRatings"));
    expect(screen.queryByRole("button", tone)).not.toBeInTheDocument();
    await user.click(tab("match.postMatchTeamTalk"));

    expect(screen.getByRole("button", tone)).toHaveAttribute("aria-pressed", "true");
  });

  /**
   * Given the post-match screen
   * When a screen reader reaches its tabs
   * Then the tab list has a name.
   */
  it("names the tab list", async () => {
    await openOnTeamTalk();

    expect(screen.getByRole("tablist", { name: "Match Details" })).toBeInTheDocument();
  });
});

// ---------------------------------------------------------------------------
// computeGoalSources unit tests
// ---------------------------------------------------------------------------

function makeEvent(event_type: string, side: "Home" | "Away", zone = "Midfield"): MatchEvent {
  return { minute: 1, event_type, side, zone, player_id: null, secondary_player_id: null };
}

describe("computeGoalSources", (): void => {
  it("counts open-play goals", (): void => {
    const events: MatchEvent[] = [makeEvent("Goal", "Home")];
    expect(computeGoalSources(events, "Home")).toEqual({
      openPlay: 1,
      corners: 0,
      freekicks: 0,
      penalties: 0,
    });
  });

  it("counts corner goals for the correct side only", (): void => {
    // Away earns a corner, but Home scores — should be open play for Home, not corner
    const events: MatchEvent[] = [makeEvent("Corner", "Away"), makeEvent("Goal", "Home")];
    expect(computeGoalSources(events, "Home")).toEqual({
      openPlay: 1,
      corners: 0,
      freekicks: 0,
      penalties: 0,
    });
    // Away scoring after their own corner is a corner goal
    const events2: MatchEvent[] = [makeEvent("Corner", "Away"), makeEvent("Goal", "Away")];
    expect(computeGoalSources(events2, "Away")).toEqual({
      openPlay: 0,
      corners: 1,
      freekicks: 0,
      penalties: 0,
    });
  });

  it("only counts attacking-third free kicks as set-piece windows", (): void => {
    // Home FK in HomeDefense (their own third) should NOT open a set-piece window
    const defensive = makeEvent("FreeKick", "Home", "HomeDefense");
    const goal = makeEvent("Goal", "Home");
    expect(computeGoalSources([defensive, goal], "Home")).toEqual({
      openPlay: 1,
      corners: 0,
      freekicks: 0,
      penalties: 0,
    });
    // Home FK in AwayDefense (their attacking third) SHOULD open a window
    const attacking = makeEvent("FreeKick", "Home", "AwayDefense");
    expect(computeGoalSources([attacking, goal], "Home")).toEqual({
      openPlay: 0,
      corners: 0,
      freekicks: 1,
      penalties: 0,
    });
  });

  it("clears the set-piece window on defensive events", (): void => {
    const events: MatchEvent[] = [
      makeEvent("Corner", "Home"),
      makeEvent("Clearance", "Away"),
      makeEvent("Goal", "Home"),
    ];
    expect(computeGoalSources(events, "Home")).toEqual({
      openPlay: 1,
      corners: 0,
      freekicks: 0,
      penalties: 0,
    });
  });

  it("counts penalty goals", (): void => {
    const events: MatchEvent[] = [makeEvent("PenaltyGoal", "Home")];
    expect(computeGoalSources(events, "Home")).toEqual({
      openPlay: 0,
      corners: 0,
      freekicks: 0,
      penalties: 1,
    });
  });
});
