import { fireEvent, render, screen } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";
import { changeAppLanguage, i18nReady } from "../../i18n";
import { AbandonedMatchNotice } from "./AbandonedMatchNotice";
import { type Abandonment, abandonmentOf } from "./abandonment";

beforeAll(async () => {
  await i18nReady;
  await changeAppLanguage("en");
});

const renderNotice = (shortSide: Abandonment["shortSide"], onContinue?: () => void) =>
  render(
    <AbandonedMatchNotice
      abandonment={{ minute: 71, shortSide }}
      homeName="Alpha FC"
      awayName="Beta FC"
      onContinue={onContinue}
    />,
  );

/**
 * Given a match abandoned because of its home side, its away side, or both
 * When the notice is shown
 * Then it says whose players ran out, in which minute, and who has the win, if anybody
 */
it.each([
  ["Home", "Alpha FC had fewer than seven players", "the win goes to Beta FC"],
  ["Away", "Beta FC had fewer than seven players", "the win goes to Alpha FC"],
  ["Both", "Both sides had fewer than seven players", "the score stands"],
] as const)("says what ended the match when %s fell short", (shortSide, reason, outcome) => {
  const { container } = renderNotice(shortSide);

  expect(container).toHaveTextContent(reason);
  expect(container).toHaveTextContent("minute 71");
  expect(container).toHaveTextContent(outcome);
});

/** Given the notice on the match screen, when Continue is pressed twice, then it moves on once. */
it("moves on once", () => {
  const onContinue = vi.fn();
  renderNotice("Home", onContinue);
  const button = screen.getByRole("button", { name: "Continue" });

  fireEvent.click(button);
  fireEvent.click(button);

  expect(onContinue).toHaveBeenCalledOnce();
});

/**
 * Given the events of a match each side, both or neither was too short to finish
 * When they are read
 * Then they tell which, and a match played out is not abandoned
 */
it("reads from the events whose players ran out", () => {
  const ending = (side: "Home" | "Away") => ({ minute: 71, event_type: "MatchAbandoned", side });
  const red = { minute: 71, event_type: "RedCard", side: "Home" as const };

  expect(abandonmentOf([red, ending("Away")])).toEqual({ minute: 71, shortSide: "Away" });
  expect(abandonmentOf([ending("Home"), ending("Away")])?.shortSide).toBe("Both");
  expect(abandonmentOf([red])).toBeNull();
});
