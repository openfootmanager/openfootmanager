import { beforeAll, describe, expect, it } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import { BOARD_CARD_ID } from "../home/boardCardId";
import { boardWarningAlert } from "./boardWarningAlert";

beforeAll(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

const t = (key: string) => i18n.t(key);

describe("boardWarningAlert", () => {
  /**
   * Given the board's first warning on record, its concern now the club's finances, and a board
   *       card on Home
   * When the dashboard builds its alerts
   * Then one warn-level alert says so and leads to the card
   */
  it("names the board's concern and opens its card", () => {
    expect(boardWarningAlert({ warning: "warned", warning_cause: "finances" }, true, t)).toEqual({
      id: "board_warning",
      text: "The board has warned you. What concerns it now: the club's finances",
      tab: "Home",
      sectionId: BOARD_CARD_ID,
      severity: "warn",
    });
  });

  /**
   * Given a warning and no board card on Home
   * When the dashboard builds its alerts
   * Then the alert says the same and leads nowhere
   */
  it("keeps the warning, leading nowhere, when Home has no card", () => {
    expect(boardWarningAlert({ warning: "warned", warning_cause: "finances" }, false, t)).toEqual({
      id: "board_warning",
      text: "The board has warned you. What concerns it now: the club's finances",
      tab: null,
      severity: "warn",
    });
  });

  /**
   * Given one warning on record, sent over the results
   * When the concern moves to the finances and then to both, with no new letter
   * Then the alert names the concern of the moment, and never says the warning was given for it
   */
  it("follows the board's concern while the same warning stands", () => {
    const texts = (["results", "finances", "both"] as const).map(
      (cause) => boardWarningAlert({ warning: "warned", warning_cause: cause }, true, t)?.text,
    );

    expect(texts).toEqual([
      "The board has warned you. What concerns it now: your results",
      "The board has warned you. What concerns it now: the club's finances",
      "The board has warned you. What concerns it now: your results and the club's finances",
    ]);
  });

  /**
   * Given a final warning, its concern both results and finances
   * When the dashboard builds its alerts
   * Then the alert says final warning and names both
   */
  it("says final warning and names both concerns", () => {
    expect(
      boardWarningAlert({ warning: "final_warning", warning_cause: "both" }, true, t)?.text,
    ).toBe(
      "You are on a final warning from the board. What concerns it now: your results and the club's finances",
    );
  });

  /**
   * Given no warning on record, and a standing not yet answered
   * When the dashboard builds its alerts
   * Then there is no board alert
   */
  it("raises nothing without a warning", () => {
    expect(boardWarningAlert({ warning: "none", warning_cause: "results" }, true, t)).toBeNull();
    expect(boardWarningAlert(null, true, t)).toBeNull();
  });
});
