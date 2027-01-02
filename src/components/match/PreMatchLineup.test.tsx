import { describe, it, expect, vi } from "vitest";
import { render, screen, fireEvent, within } from "@testing-library/react";
import {
  parseFormationNeeds,
  starterBadgeStyle,
  getStatVal,
  POSITION_KEY_STATS,
} from "./PreMatchLineup";
import PreMatchLineup from "./PreMatchLineup";
import { ratingTierClass } from "../../lib/ratingTier";
import type { EnginePlayerData, EngineTeamData } from "./types";

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("../../hooks/useConditionBands", async () => {
  const { cannedConditionBandsModule } = await import("../../test-utils/conditionBands");
  return cannedConditionBandsModule();
});

// Mock react-i18next
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, arg?: unknown) => {
      if (typeof arg === "string") {
        return arg;
      }

      if (
        typeof arg === "object" &&
        arg !== null &&
        "count" in arg &&
        typeof (arg as Record<string, unknown>).count !== "undefined"
      ) {
        return `${key}:${String((arg as Record<string, unknown>).count)}`;
      }

      if (key === "match.selectForSwap") {
        return "Select for swap";
      }

      if (key === "match.swapWithSelectedStarter") {
        return "Swap with selected starter";
      }

      return key;
    },
  }),
}));

// ---------------------------------------------------------------------------
// Minimal fixture
// ---------------------------------------------------------------------------

const makePlayer = (overrides: Partial<EnginePlayerData> = {}): EnginePlayerData => ({
  id: "p1",
  name: "Test Player",
  position: "Midfielder",
  ovr: 70,
  condition: 100,
  pace: 70,
  stamina: 70,
  strength: 70,
  agility: 70,
  passing: 70,
  shooting: 70,
  tackling: 70,
  dribbling: 70,
  defending: 70,
  positioning: 70,
  vision: 70,
  decisions: 70,
  composure: 70,
  aggression: 50,
  teamwork: 70,
  leadership: 50,
  handling: 70,
  reflexes: 70,
  aerial: 70,
  traits: [],
  role: "Standard",
  ...overrides,
});

// ---------------------------------------------------------------------------
// parseFormationNeeds
// ---------------------------------------------------------------------------

describe("parseFormationNeeds", () => {
  it("parses standard 3-part formations", () => {
    expect(parseFormationNeeds("4-4-2")).toEqual({
      Goalkeeper: 1,
      Defender: 4,
      Midfielder: 4,
      Forward: 2,
    });
    expect(parseFormationNeeds("4-3-3")).toEqual({
      Goalkeeper: 1,
      Defender: 4,
      Midfielder: 3,
      Forward: 3,
    });
    expect(parseFormationNeeds("3-5-2")).toEqual({
      Goalkeeper: 1,
      Defender: 3,
      Midfielder: 5,
      Forward: 2,
    });
  });

  it("parses 4-part formations (always 1 GK, mid = sum of middle parts)", () => {
    expect(parseFormationNeeds("4-2-3-1")).toEqual({
      Goalkeeper: 1,
      Defender: 4,
      Midfielder: 5,
      Forward: 1,
    });
    expect(parseFormationNeeds("4-1-4-1")).toEqual({
      Goalkeeper: 1,
      Defender: 4,
      Midfielder: 5,
      Forward: 1,
    });
    expect(parseFormationNeeds("3-4-1-2")).toEqual({
      Goalkeeper: 1,
      Defender: 3,
      Midfielder: 5,
      Forward: 2,
    });
    expect(parseFormationNeeds("4-3-2-1")).toEqual({
      Goalkeeper: 1,
      Defender: 4,
      Midfielder: 5,
      Forward: 1,
    });
  });

  it("returns default 4-4-2 for unparsable input", () => {
    expect(parseFormationNeeds("invalid")).toEqual({
      Goalkeeper: 1,
      Defender: 4,
      Midfielder: 4,
      Forward: 2,
    });
    expect(parseFormationNeeds("")).toEqual({
      Goalkeeper: 1,
      Defender: 4,
      Midfielder: 4,
      Forward: 2,
    });
  });
});

describe("starterBadgeStyle", () => {
  it("keeps the club tint but draws the number in the theme foreground", () => {
    expect(starterBadgeStyle("#008866")).toEqual({
      backgroundColor: "#00886630",
      color: "var(--color-fg)",
      borderColor: "#00886655",
      borderWidth: 1,
      borderStyle: "solid",
    });
  });

  it("normalizes 3-digit hex colors before applying alpha variants", () => {
    expect(starterBadgeStyle("#123")).toEqual({
      backgroundColor: "#11223330",
      color: "var(--color-fg)",
      borderColor: "#11223355",
      borderWidth: 1,
      borderStyle: "solid",
    });
  });

  it("falls back to a readable neutral badge for very light team colors", () => {
    expect(starterBadgeStyle("#ffffff")).toEqual({
      backgroundColor: "#f8fafc",
      color: "#334155",
      borderColor: "#cbd5e1",
      borderWidth: 1,
      borderStyle: "solid",
    });
  });
});

// ---------------------------------------------------------------------------
// getStatVal
// ---------------------------------------------------------------------------

describe("getStatVal", () => {
  const player = makePlayer({ pace: 85, shooting: 72 });

  it("returns the attribute value for a valid key", () => {
    expect(getStatVal(player, "pace")).toBe(85);
    expect(getStatVal(player, "shooting")).toBe(72);
  });

  it("returns 0 for a non-existent key", () => {
    expect(getStatVal(player, "nonexistent")).toBe(0);
  });
});

// ---------------------------------------------------------------------------
// POSITION_KEY_STATS
// ---------------------------------------------------------------------------

describe("POSITION_KEY_STATS", () => {
  it("has entries for all four positions", () => {
    expect(Object.keys(POSITION_KEY_STATS)).toEqual([
      "Goalkeeper",
      "Defender",
      "Midfielder",
      "Forward",
    ]);
  });

  it("each position has 3 stat entries with label and key", () => {
    for (const pos of Object.keys(POSITION_KEY_STATS)) {
      expect(POSITION_KEY_STATS[pos]).toHaveLength(3);
      for (const stat of POSITION_KEY_STATS[pos]) {
        expect(stat).toHaveProperty("label");
        expect(stat).toHaveProperty("key");
      }
    }
  });
});

// ---------------------------------------------------------------------------
// PreMatchLineup component
// ---------------------------------------------------------------------------

const makeTeam = (overrides: Partial<EngineTeamData> = {}): EngineTeamData => ({
  id: "team1",
  name: "Test FC",
  formation: "4-4-2",
  play_style: "Balanced",
  players: [
    makePlayer({
      id: "gk1",
      name: "GK One",
      position: "Goalkeeper",
      handling: 80,
      reflexes: 80,
      aerial: 60,
      positioning: 70,
      composure: 65,
    }),
    makePlayer({ id: "d1", name: "Def One", position: "Defender" }),
    makePlayer({ id: "m1", name: "Mid One", position: "Midfielder" }),
    makePlayer({ id: "f1", name: "Fwd One", position: "Forward", shooting: 85, pace: 80 }),
  ],
  ...overrides,
});

const defaultProps = {
  userTeam: makeTeam(),
  userBench: [makePlayer({ id: "b1", name: "Bench One", position: "Midfielder", condition: 90 })],
  oppTeam: makeTeam({ id: "opp", name: "Rival United", formation: "3-5-2", play_style: "Counter" }),
  userColor: "#00ff00",
  homeTeamColor: "#ff0000",
  awayTeamColor: "#0000ff",
  userSide: "Home" as const,
  formationNeeds: { Goalkeeper: 1, Defender: 4, Midfielder: 4, Forward: 2 },
  selectedStarterId: null as string | null,
  isAutoSelecting: false,
  onSelectStarter: vi.fn(),
  onSwap: vi.fn(),
  onAutoSelect: vi.fn(),
};

describe("PreMatchLineup component", () => {
  /**
   * Given a starter at 72 and a substitute at 20, which the old screen thresholds read otherwise
   * When the lineup lists them
   * Then each figure takes the tone of the backend's band.
   */
  it("paints each condition in its backend band", () => {
    const props = {
      ...defaultProps,
      userTeam: makeTeam({
        players: [makePlayer({ id: "f1", name: "Fwd One", position: "Forward", condition: 72 })],
      }),
      userBench: [makePlayer({ id: "b1", name: "Bench One", condition: 20 })],
    };

    render(<PreMatchLineup {...props} />);

    expect(screen.getByText("72%")).toHaveClass("text-tone-fair");
    expect(screen.getByText("20%")).toHaveClass("text-tone-bad");
  });

  it("renders starting XI header and player names", () => {
    render(<PreMatchLineup {...defaultProps} />);
    expect(screen.getByText("match.startingXI")).toBeInTheDocument();
    expect(screen.getByText("GK One")).toBeInTheDocument();
    expect(screen.getByText("Def One")).toBeInTheDocument();
    expect(screen.getByText("Mid One")).toBeInTheDocument();
    expect(screen.getByText("Fwd One")).toBeInTheDocument();
  });

  /**
   * Given a forward whose shooting is 77 and pace 76, either side of the A-tier cut-off, and a bench
   *       midfielder with the same two stats
   * When the lineup lists them
   * Then each key stat takes the colour of its backend tier (B and A), for starter and bench alike.
   */
  it("colours each key stat by its backend tier", () => {
    const props = {
      ...defaultProps,
      userTeam: makeTeam({
        players: [
          makePlayer({ id: "f1", name: "Fwd Tier", position: "Forward", shooting: 77, pace: 76 }),
        ],
      }),
      userBench: [
        makePlayer({
          id: "b1",
          name: "Bench Tier",
          position: "Forward",
          shooting: 77,
          pace: 76,
          condition: 90,
        }),
      ],
    };
    render(<PreMatchLineup {...props} />);

    for (const name of ["Fwd Tier", "Bench Tier"]) {
      const row = screen.getByText(name).closest("div.flex") as HTMLElement;
      const aTier = within(row)
        .getAllByText("77")
        .filter((element) => element.className.includes("tabular-nums"));
      const bTier = within(row)
        .getAllByText("76")
        .filter((element) => element.className.includes("tabular-nums"));
      expect(aTier.length, name).toBeGreaterThan(0);
      expect(bTier.length, name).toBeGreaterThan(0);
      for (const element of aTier) {
        expect(element, name).toHaveClass(...ratingTierClass("A", "text").split(" "));
      }
      for (const element of bTier) {
        expect(element, name).toHaveClass(...ratingTierClass("B", "text").split(" "));
      }
    }
  });

  /**
   * Given bench players rated 76 and 77, either side of the A-tier cut-off
   * When the lineup lists the bench
   * Then each rating pill takes the badge colour of its backend tier (B and A), not a cut-off of
   *      the lineup's own.
   */
  it("colours the bench rating pill by its backend tier", () => {
    const props = {
      ...defaultProps,
      userBench: [
        makePlayer({ id: "b76", name: "Bench Seventy Six", ovr: 76, condition: 90 }),
        makePlayer({ id: "b77", name: "Bench Seventy Seven", ovr: 77, condition: 90 }),
      ],
    };
    render(<PreMatchLineup {...props} />);

    const pillOf = (name: string, rating: string) =>
      within(screen.getByText(name).closest("div.flex") as HTMLElement)
        .getAllByText(rating)
        .find((element) => element.className.includes("rounded-full"));
    expect(pillOf("Bench Seventy Seven", "77")).toHaveClass(
      ...ratingTierClass("A", "badge").split(" "),
    );
    expect(pillOf("Bench Seventy Six", "76")).toHaveClass(
      ...ratingTierClass("B", "badge").split(" "),
    );
  });

  it("renders bench section with substitutes", () => {
    render(<PreMatchLineup {...defaultProps} />);
    expect(screen.getByText("match.substitutes")).toBeInTheDocument();
    expect(screen.getByText("Bench One")).toBeInTheDocument();
  });

  it("renders auto-select button and calls onAutoSelect", () => {
    const onAutoSelect = vi.fn();
    render(<PreMatchLineup {...defaultProps} onAutoSelect={onAutoSelect} />);
    const autoBtn = screen.getByText("match.autoSelectXI");
    expect(autoBtn).toBeInTheDocument();
    fireEvent.click(autoBtn.closest("button")!);
    expect(onAutoSelect).toHaveBeenCalledOnce();
  });

  it("shows 'selecting' text when isAutoSelecting is true", () => {
    render(<PreMatchLineup {...defaultProps} isAutoSelecting={true} />);
    expect(screen.getByText("match.selecting")).toBeInTheDocument();
  });

  it("calls onSelectStarter when a starter is clicked", () => {
    const onSelectStarter = vi.fn();
    render(<PreMatchLineup {...defaultProps} onSelectStarter={onSelectStarter} />);
    fireEvent.click(screen.getByText("Mid One"));
    expect(onSelectStarter).toHaveBeenCalledWith("m1");
  });

  it("offers a context menu action to select a starter for swapping", () => {
    const onSelectStarter = vi.fn();

    render(<PreMatchLineup {...defaultProps} onSelectStarter={onSelectStarter} />);

    fireEvent.contextMenu(screen.getByTestId("pre-match-starter-m1"));
    fireEvent.click(
      within(screen.getByRole("menu")).getByRole("menuitem", {
        name: "Select for swap",
      }),
    );

    expect(onSelectStarter).toHaveBeenCalledWith("m1");
  });

  it("shows swap prompt when a starter is selected", () => {
    render(<PreMatchLineup {...defaultProps} selectedStarterId="m1" />);
    expect(screen.getByText("match.swapPrompt")).toBeInTheDocument();
    expect(screen.getByText("match.cancel")).toBeInTheDocument();
  });

  it("offers a context menu action to clear the selected starter", () => {
    const onSelectStarter = vi.fn();

    render(
      <PreMatchLineup {...defaultProps} selectedStarterId="m1" onSelectStarter={onSelectStarter} />,
    );

    fireEvent.contextMenu(screen.getByTestId("pre-match-starter-m1"));
    fireEvent.click(
      within(screen.getByRole("menu")).getByRole("menuitem", {
        name: "match.cancel",
      }),
    );

    expect(onSelectStarter).toHaveBeenCalledWith(null);
  });

  it("calls onSwap when bench player is clicked while a starter is selected", () => {
    const onSwap = vi.fn();
    render(<PreMatchLineup {...defaultProps} selectedStarterId="m1" onSwap={onSwap} />);
    fireEvent.click(screen.getByText("Bench One"));
    expect(onSwap).toHaveBeenCalledWith("b1");
  });

  it("offers a context menu action to swap in a bench player", () => {
    const onSwap = vi.fn();

    render(<PreMatchLineup {...defaultProps} selectedStarterId="m1" onSwap={onSwap} />);

    fireEvent.contextMenu(screen.getByTestId("pre-match-bench-b1"));
    fireEvent.click(
      within(screen.getByRole("menu")).getByRole("menuitem", {
        name: "Swap with selected starter",
      }),
    );

    expect(onSwap).toHaveBeenCalledWith("b1");
  });

  it("renders formation fit indicators", () => {
    render(<PreMatchLineup {...defaultProps} />);
    // With 1 GK and formationNeeds.Goalkeeper=1, should show 1/1
    expect(screen.getByText("match.formationFit")).toBeInTheDocument();
  });

  it("shows empty bench message when no bench players", () => {
    render(<PreMatchLineup {...defaultProps} userBench={[]} />);
    expect(screen.getByText("match.noBenchAvailable2")).toBeInTheDocument();
  });

  it("renders player condition percentages", () => {
    render(<PreMatchLineup {...defaultProps} />);
    // All default players have condition=100, bench has 90
    const pcts = screen.getAllByText("100%");
    expect(pcts.length).toBeGreaterThanOrEqual(4);
    expect(screen.getByText("90%")).toBeInTheDocument();
  });
});
