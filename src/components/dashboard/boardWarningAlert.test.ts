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
   * Given the board's first warning on record, blamed on the club's finances
   * When the dashboard builds its alerts
   * Then one warn-level alert names the finances and leads to the board's card on Home
   */
  it("names what a warning blames and opens the board's card", () => {
    expect(boardWarningAlert({ warning: "warned", warning_cause: "finances" }, t)).toEqual({
      id: "board_warning",
      text: "The board has warned you over the club's finances — see what it expects",
      tab: "Home",
      sectionId: BOARD_CARD_ID,
      severity: "warn",
    });
  });

  /**
   * Given a final warning blamed on both results and finances
   * When the dashboard builds its alerts
   * Then the alert says final warning and names both
   */
  it("says final warning and names both causes", () => {
    expect(boardWarningAlert({ warning: "final_warning", warning_cause: "both" }, t)?.text).toBe(
      "Final warning from the board over your results and the club's finances — see what it expects",
    );
  });

  /**
   * Given no warning on record, and a standing not yet answered
   * When the dashboard builds its alerts
   * Then there is no board alert
   */
  it("raises nothing without a warning", () => {
    expect(boardWarningAlert({ warning: "none", warning_cause: "results" }, t)).toBeNull();
    expect(boardWarningAlert(null, t)).toBeNull();
  });
});
