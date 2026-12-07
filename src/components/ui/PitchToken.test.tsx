import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import { condBgColor } from "../../lib/playerConditionDisplay";
import { PitchToken, pitchTokenSummary, type PitchFitTone } from "./PitchToken";

/**
 * #330 — each channel of the token says one thing: the ring is position fit,
 * the bar is condition (length and colour), and the words carry both. Uses the
 * real i18n hook.
 */

function renderToken(condition: number, fitTone: PitchFitTone) {
  render(
    <PitchToken name="Rossi" positionAbbr="ST" ovr={74} condition={condition} fitTone={fitTone} />,
  );
  return screen.getByTestId("pitch-token-condition-fill");
}

describe("PitchToken condition bar", () => {
  beforeAll(async () => {
    await i18nReady;
  });

  /**
   * Given any player
   * When the token renders
   * Then the condition track is a thin (h-1) line that does not span the token's full width.
   */
  it("draws the condition track as a thin, shortened line", () => {
    const fill = renderToken(90, "exact");
    expect(fill.parentElement).toHaveClass("h-1", "w-2/3");
  });

  /**
   * Given a fully rested player playing out of position
   * When the token renders
   * Then the bar colour is the colour of 95% condition, not a fit warning
   */
  it("does not let an out-of-position fit turn a rested player's bar red", () => {
    const fill = renderToken(95, "out");

    expect(fill.className).toContain(condBgColor(95));
    expect(fill.className).not.toContain("bg-red");
  });

  /**
   * Given a worn-out player in exactly the right slot
   * When the token renders
   * Then the bar is the warning colour for 30% condition
   */
  it("shows a tired in-position player's bar as the low-condition colour", () => {
    const fill = renderToken(30, "exact");

    expect(fill.className).toContain(condBgColor(30));
  });

  /**
   * Given the same condition in every fit tone
   * When each token renders
   * Then the bar colour is identical, and matches the shared condition colour
   *      the training tab uses
   */
  it.each(["exact", "adapted", "out", "empty"] as const)(
    "colours 65 percent condition the same way for %s fit",
    (fitTone) => {
      const fill = renderToken(65, fitTone);

      expect(fill.className).toContain(condBgColor(65));
    },
  );

  /**
   * Given a 74% condition player adapted to the slot
   * When the token renders
   * Then hovering (tooltip) and screen readers (description) get both signals in words
   */
  it("spells out condition and position familiarity in words", () => {
    renderToken(74, "adapted");

    expect(screen.getByText("Condition 74% · Can play there")).toHaveClass("sr-only");
    fireEvent.mouseEnter(screen.getByText("Rossi"));
    expect(screen.getByRole("tooltip")).toHaveTextContent("Condition 74% · Can play there");
  });

  /**
   * Given an empty-fit token (no slot verdict)
   * When it renders
   * Then only the condition is spelled out
   */
  it("omits the fit when there is none to state", () => {
    renderToken(80, "empty");

    fireEvent.mouseEnter(screen.getByText("Rossi"));
    expect(screen.getByRole("tooltip")).toHaveTextContent("Condition 80%");
  });

  const portraitless = (fitTone: PitchFitTone) =>
    render(
      <PitchToken
        name="A"
        positionAbbr="GK"
        ovr={70}
        condition={90}
        fitTone={fitTone}
        hidePortrait
      />,
    ).container;

  /**
   * Given a player deployed out of position
   * When the token renders
   * Then the disc gets the danger ring and the position badge the filled danger dot: the
   *      pitch's legend and count say red for out of position, so the ring must too.
   */
  it("rings an out-of-position player in the danger tone and fills the dot", () => {
    const container = portraitless("out");

    expect(container.innerHTML).toContain("ring-2 ring-danger-solid");
    expect(container.innerHTML).not.toContain("ring-warning");
    expect(screen.getByTestId("familiarity-dot")).toHaveClass("bg-danger-solid");
  });

  /**
   * Given a player deployed in a position he can play but is not his own
   * When the token renders
   * Then the disc gets the accent ring and the badge a hollow accent dot: the pitch's legend
   *      reads adapted fit as yellow, so the ring must show it.
   */
  it("rings an adapted player in the accent tone with a hollow accent dot", () => {
    const container = portraitless("adapted");

    expect(container.innerHTML).toContain("ring-2 ring-accent-500");
    expect(container.innerHTML).not.toContain("ring-danger");
    expect(screen.getByTestId("familiarity-dot")).toHaveClass("bg-panel", "border-accent-500");
  });

  /**
   * Given a player in his natural position
   * When the token renders
   * Then nothing marks it: the quiet ring and no dot.
   */
  it("leaves a natural position unmarked", () => {
    const container = portraitless("exact");

    expect(container.innerHTML).not.toContain("ring-success");
    expect(container.innerHTML).not.toContain("ring-danger-solid");
    expect(screen.queryByTestId("familiarity-dot")).not.toBeInTheDocument();
  });
});

describe("PitchToken summary reachability", () => {
  beforeAll(async () => {
    await i18nReady;
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  /**
   * Given a focused token whose role control swallows every keydown
   * When Escape is pressed on that control
   * Then the summary is dismissed anyway and focus stays put
   */
  it("dismisses the summary on Escape pressed inside a keydown-swallowing child", () => {
    render(
      <PitchToken name="Rossi" positionAbbr="ST" ovr={74} condition={74} focused>
        <div onKeyDown={(e) => e.stopPropagation()}>
          <button type="button">Role</button>
        </div>
      </PitchToken>,
    );
    const role = screen.getByRole("button", { name: "Role" });
    role.focus();
    expect(screen.getByRole("tooltip")).toBeInTheDocument();

    fireEvent.keyDown(role, { key: "Escape" });

    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    expect(role).toHaveFocus();
  });

  /**
   * Given a focused token showing its summary inside a dialog
   * When Escape dismisses the summary
   * Then the keydown is marked handled, so the dialog does not close on it.
   */
  it("marks the Escape that dismisses the summary as handled", () => {
    render(<PitchToken name="Rossi" positionAbbr="ST" ovr={74} condition={74} focused />);
    expect(screen.getByRole("tooltip")).toBeInTheDocument();

    const notPrevented = fireEvent.keyDown(window, { key: "Escape" });

    expect(notPrevented).toBe(false);
  });

  /**
   * Given a hovered token and a summary offset from it
   * When the pointer leaves the token and enters the summary within the grace period
   * Then the summary stays open, and closes once the pointer leaves it
   */
  it("keeps the summary open while the pointer moves onto it", () => {
    vi.useFakeTimers();
    render(<PitchToken name="Rossi" positionAbbr="ST" ovr={74} condition={74} />);
    const name = screen.getByText("Rossi");
    fireEvent.mouseEnter(name);

    fireEvent.mouseLeave(name);
    act(() => {
      vi.advanceTimersByTime(50);
    });
    fireEvent.mouseEnter(screen.getByRole("tooltip"));
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(screen.getByRole("tooltip")).toBeInTheDocument();

    fireEvent.mouseLeave(screen.getByRole("tooltip"));
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  /**
   * Given a hovered token
   * When the pointer leaves it and never returns
   * Then the summary closes after the grace period
   */
  it("closes the summary after the pointer leaves for good", () => {
    vi.useFakeTimers();
    render(<PitchToken name="Rossi" positionAbbr="ST" ovr={74} condition={74} />);
    fireEvent.mouseEnter(screen.getByText("Rossi"));

    fireEvent.mouseLeave(screen.getByText("Rossi"));
    act(() => {
      vi.advanceTimersByTime(1000);
    });

    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});

describe("pitchTokenSummary", () => {
  /** A `t` that shows which key was asked for and with what values. */
  const t = (key: string, options?: Record<string, unknown>) =>
    options
      ? `${key}(${Object.entries(options)
          .map(([name, value]) => `${name}=${String(value)}`)
          .join(", ")})`
      : key;

  /**
   * Given a graded player and one the lineup cannot grade yet
   * When the summary is asked for
   * Then a graded one says his rounded condition and his fit, and one with no verdict says his
   *      condition alone: the one formatter for the token's hover and the pitch's list for a screen
   *      reader.
   */
  it.each([
    ["exact", 87.6, "squad.pitchTokenTooltip(condition=88, fit=squad.naturalFit)"],
    ["adapted", 40.2, "squad.pitchTokenTooltip(condition=40, fit=squad.adaptedFit)"],
    ["out", 100, "squad.pitchTokenTooltip(condition=100, fit=squad.outOfPosition)"],
    ["empty", 63.5, "squad.pitchTokenConditionOnly(condition=64)"],
  ] as const)("reads %s at condition %s", (fitTone, condition, expected) => {
    expect(pitchTokenSummary(t, condition, fitTone)).toBe(expected);
  });
});

describe("PitchToken role markers", () => {
  beforeAll(async () => {
    await i18nReady;
  });

  const markers = [
    { key: "captain", shortLabel: "C", toneClassName: "border-accent-500 bg-accent-500 text-white" },
    { key: "penalty_taker", shortLabel: "PK", toneClassName: "border-primary-500 bg-primary-500 text-white" },
    { key: "free_kick_taker", shortLabel: "FK", toneClassName: "border-success-600 bg-success-600 text-white" },
  ];

  /**
   * Given a player holding three match roles (C, PK, FK)
   * When the token renders
   * Then the markers sit in a column at the avatar's left, centred on it: overlaid in the
   *      avatar's own box (like the position badge), not in flow, so the avatar stays on the
   *      slot point and the name keeps its row.
   */
  it("lays the role markers out in a column at the avatar's left", () => {
    render(
      <PitchToken
        name="坦丘"
        positionAbbr="前腰"
        position="AttackingMidfielder"
        ovr={84}
        condition={94}
        hidePortrait
        markers={markers}
      />,
    );

    const markerCol = screen.getByText("PK").parentElement!;
    expect(markerCol).toHaveClass("absolute", "flex-col");
    // The column and the position badge share the avatar's relative box.
    const badgeBox = screen.getByText("前腰").parentElement!.parentElement!;
    expect(markerCol.parentElement).toBe(badgeBox.parentElement);
  });
});

describe("PitchToken position badge", () => {
  beforeAll(async () => {
    await i18nReady;
  });

  /**
   * Given a multi-character position abbreviation (a CJK label such as 左中场)
   * When the token renders
   * Then the badge keeps it on one line: a wrapped label overlaps the role markers and the name.
   */
  it("keeps a multi-character position abbreviation on one line", () => {
    render(
      <PitchToken
        name="坦丘"
        positionAbbr="左中场"
        position="LeftMidfielder"
        ovr={84}
        condition={94}
        hidePortrait
      />,
    );

    expect(screen.getByText("左中场")).toHaveClass("whitespace-nowrap");
  });
});
