import { describe, expect, it } from "vitest";

import en from "../../i18n/locales/en.json";
import {
  buildLoanPeriodOptions,
  formatTransferFeeInput,
  getDefaultLoanPeriodId,
  getLoanPeriodIdForEndDate,
  getTransferOfferBadgeVariant,
  getTransferOfferStatusLabel,
  formatMillionsInput,
  mapTransferNegotiationError,
  parseMillionsInput,
  stepMillionsInput,
  normalizeTransferNegotiationFeedback,
  parseTransferFeeInput,
} from "./TransfersTab.helpers";

const t = (key: string) => key;

function translateEnglishOfferLabel(key: string): string {
  const name = key.slice("transfers.".length) as keyof typeof en.transfers;
  return en.transfers[name] ?? key;
}

/** Loan dates with the backend naming the season's last day of loan, unless a test says other. */
const dates = (today: string, latestEnd: string, seasonEnd: string | null = "2027-05-24") => ({
  today,
  latestEnd,
  seasonEnd,
  seasonOverByNewYear: false,
});

describe("TransfersTab.helpers", () => {
  // Given a funds-related registration void, when displaying it, then its label explains the funds failure.
  it("labels an unaffordable registration with its funds reason", () => {
    expect(
      getTransferOfferStatusLabel(translateEnglishOfferLabel, "Withdrawn", "InsufficientFunds"),
    ).toBe("Registration failed: insufficient buyer funds");
  });

  // Given a loan conflict, when displaying the voided transfer, then the label names the conflict.
  it("labels a loan conflict as a registration failure", () => {
    expect(
      getTransferOfferStatusLabel(translateEnglishOfferLabel, "Withdrawn", "LoanConflict"),
    ).toBe("Registration failed: loan conflict");
  });

  // Given an unavailable player, when displaying the voided transfer, then the label names that reason.
  it("labels an unavailable player as a registration failure", () => {
    expect(
      getTransferOfferStatusLabel(translateEnglishOfferLabel, "Withdrawn", "PlayerUnavailable"),
    ).toBe("Registration failed: player unavailable");
  });

  // Given a final execution refusal, when displaying the voided transfer, then it is shown as blocked registration.
  it("labels a final refusal as blocked registration", () => {
    expect(
      getTransferOfferStatusLabel(translateEnglishOfferLabel, "Withdrawn", "RegistrationBlocked"),
    ).toBe("Registration blocked");
  });

  // Given ordinary withdrawn talks without a registration reason, when displaying them, then the cooled-off label remains.
  it("keeps the cooled-off label for ordinary or legacy withdrawals", () => {
    expect(getTransferOfferStatusLabel((key) => key, "Withdrawn")).toBe(
      "transfers.offerStatusWithdrawn",
    );
  });

  // Given a successful offer, when displaying its status, then a stale reason cannot override acceptance.
  it("keeps accepted offers labelled as accepted", () => {
    expect(getTransferOfferStatusLabel((key) => key, "Accepted", "InsufficientFunds")).toBe(
      "transfers.offerStatusAccepted",
    );
  });

  // Given an unknown backend failure reason, when displaying it, then a localized registration label replaces the raw key.
  it("falls back to a localized label for an unknown registration reason", () => {
    expect(
      getTransferOfferStatusLabel(translateEnglishOfferLabel, "Withdrawn", "FutureReason"),
    ).toBe("Registration blocked");
  });

  it("formats and parses transfer fee input as exact money units", () => {
    expect(formatTransferFeeInput(691920)).toBe("691920");
    expect(parseTransferFeeInput("691920")).toBe(691920);
    expect(parseTransferFeeInput("€691,920")).toBe(691920);
  });

  it("builds loan period presets from the current game date", () => {
    const options = buildLoanPeriodOptions(dates("2026-08-01T12:00:00Z", "2028-06-30"));

    expect(options.map((option) => [option.id, option.endDate])).toEqual([
      ["three_months", "2026-10-30"],
      ["january_window", "2027-01-01"],
      ["end_of_season", "2027-05-24"],
      ["twelve_months", "2027-08-01"],
    ]);
    expect(options.every((option) => !option.disabled)).toBe(true);
    expect(getDefaultLoanPeriodId(dates("2026-08-01T12:00:00Z", "2028-06-30"))).toBe(
      "january_window",
    );
  });

  /**
   * Given a season, to 14 October, the backend says is over by the new year
   * When the loan lengths are listed, and the one to open on is chosen
   * Then 1 January is not among them, the other three are as they were, and the form opens on the
   *      end of the season
   */
  it("offers no loan to 1 January where the season is over by then", () => {
    const springToAutumn = {
      ...dates("2026-08-01", "2028-06-30", "2026-10-15"),
      seasonOverByNewYear: true,
    };

    const options = buildLoanPeriodOptions(springToAutumn);

    expect(options.map((option) => [option.id, option.endDate])).toEqual([
      ["three_months", "2026-10-30"],
      ["end_of_season", "2026-10-15"],
      ["twelve_months", "2027-08-01"],
    ]);
    expect(getDefaultLoanPeriodId(springToAutumn)).toBe("end_of_season");
  });

  it("disables loan period presets that outlive the player contract", () => {
    const options = buildLoanPeriodOptions(dates("2026-08-01T12:00:00Z", "2026-11-15"));

    expect(options.find((option) => option.id === "three_months")).toMatchObject({
      disabled: false,
    });
    expect(options.find((option) => option.id === "january_window")).toMatchObject({
      disabled: true,
      disabledReasonKey: "transfers.loanPeriodUnavailableContract",
    });
    expect(getDefaultLoanPeriodId(dates("2026-08-01T12:00:00Z", "2026-11-15"))).toBe(
      "three_months",
    );
  });

  // Given one year left on a contract, when choosing a year-long loan,
  // then the preset ending on the contract date remains available.
  it("allows a twelve month loan ending on the contract date", () => {
    const options = buildLoanPeriodOptions(dates("2026-08-01", "2027-08-01"));

    expect(options.find((option) => option.id === "twelve_months")).toMatchObject({
      endDate: "2027-08-01",
      disabled: false,
      disabledReasonKey: null,
    });
  });

  const seasonEndPreset = (today: string, named: string | null) =>
    buildLoanPeriodOptions(dates(today, "2029-06-30", named)).find(
      (option) => option.id === "end_of_season",
    );

  // Given a season the backend says ends for loans on 24 May, when the presets are built before
  // it, then the season-end loan ends on that day.
  it("takes the season-end loan's date from the backend", () => {
    expect(seasonEndPreset("2026-08-01", "2027-05-24")).toMatchObject({
      endDate: "2027-05-24",
      disabled: false,
    });
  });

  // Given a backend that names no season end, when the presets are built,
  // then there is no season-end loan.
  it("offers no season-end loan when the backend names no end", () => {
    expect(seasonEndPreset("2026-08-01", null)).toBeUndefined();
  });

  // Given a season end already past, when the presets are built,
  // then the season-end loan cannot be chosen.
  it("disables the season-end loan once the season's end has passed", () => {
    expect(seasonEndPreset("2027-06-01", "2027-05-24")).toMatchObject({ disabled: true });
  });

  // Given a contract ending on the season-end loan's last day, when choosing that loan,
  // then the matching preset is available and becomes the default in January.
  it("allows a season end loan ending on the contract date", () => {
    const options = buildLoanPeriodOptions(dates("2027-01-01", "2027-06-30", "2027-06-30"));

    expect(options.find((option) => option.id === "end_of_season")).toMatchObject({
      endDate: "2027-06-30",
      disabled: false,
      disabledReasonKey: null,
    });
    expect(getDefaultLoanPeriodId(dates("2027-01-01", "2027-06-30", "2027-06-30"))).toBe(
      "end_of_season",
    );
  });

  // Given an incoming offer ending with the contract, when resuming its counter,
  // then its unmatched current period remains selectable.
  it("allows an incoming loan period ending on the contract date", () => {
    const options = buildLoanPeriodOptions(dates("2026-08-01", "2027-01-28"), "2027-01-28");

    expect(options[0]).toMatchObject({
      id: "current_offer",
      disabled: false,
      disabledReasonKey: null,
    });
  });

  // Given a matching contract date outside the permitted loan duration,
  // when presenting the current offer, then duration rules still block it.
  it("keeps duration limits for loans ending on the contract date", () => {
    for (const endDate of ["2026-08-30", "2027-08-07"]) {
      const options = buildLoanPeriodOptions(dates("2026-08-01", endDate), endDate);
      expect(options[0]).toMatchObject({
        id: "current_offer",
        disabled: true,
        disabledReasonKey: "transfers.loanPeriodUnavailableRules",
      });
    }
  });

  /**
   * Given a loan that would start on 1 August 2026 and a contract that outlives it
   * When the current offer ends after 29, 30, 370 or 371 days
   * Then 30 and 370 days can be chosen, and a day less or a day more cannot.
   */
  it.each([
    ["2026-08-30", true],
    ["2026-08-31", false],
    ["2027-08-06", false],
    ["2027-08-07", true],
  ])("a loan ending on %s is out of reach: %s", (endDate, disabled) => {
    const [offer] = buildLoanPeriodOptions(dates("2026-08-01", "2029-06-30"), endDate);

    expect(offer).toMatchObject({ id: "current_offer", endDate, disabled });
  });

  it("preserves unmatched incoming loan offer dates as counter periods", () => {
    const options = buildLoanPeriodOptions(
      dates("2026-08-01T12:00:00Z", "2028-06-30"),
      "2027-01-28",
    );

    expect(options[0]).toMatchObject({
      id: "current_offer",
      labelKey: "transfers.loanPeriodCurrentOffer",
      endDate: "2027-01-28",
      disabled: false,
    });
    expect(
      getLoanPeriodIdForEndDate(dates("2026-08-01T12:00:00Z", "2028-06-30"), "2027-01-28"),
    ).toBe("current_offer");
  });

  it("normalizes transfer feedback fee params for display", () => {
    expect(
      normalizeTransferNegotiationFeedback({
        mood: "firm",
        headline_key: "headline",
        detail_key: "detail",
        tension: 40,
        patience: 60,
        round: 1,
        params: { fee: "691920" },
      }),
    ).toMatchObject({
      params: { fee: "€691,920" },
    });
  });

  it("maps statuses to transfer offer badge variants and labels", () => {
    expect(getTransferOfferBadgeVariant("Pending")).toBe("accent");
    expect(getTransferOfferBadgeVariant("Accepted")).toBe("success");
    expect(getTransferOfferStatusLabel(t, "Withdrawn")).toBe("transfers.offerStatusWithdrawn");
  });

  /**
   * Given the backend's expired-offer key, as Tauri hands it to the screen (a string, or an Error
   *       that carries it), and the English text that key once was
   * When a counter's error is mapped
   * Then the key gets the negotiation's own message, and the English text does not (the backend
   *      has not sent it since the errors became keys).
   */
  it("maps the expired-offer key to the negotiation's own message", () => {
    expect(mapTransferNegotiationError(t, "be.error.transfers.offerNotPending")).toBe(
      "transfers.negotiationExpiredError",
    );
    expect(mapTransferNegotiationError(t, new Error("be.error.transfers.offerNotPending"))).toBe(
      "transfers.negotiationExpiredError",
    );
    expect(mapTransferNegotiationError(t, "Offer not found or not pending")).not.toBe(
      "transfers.negotiationExpiredError",
    );
  });

  /**
   * Given an amount of euros
   * When it is written into the bid input, which counts in millions
   * Then every euro is there (no rounding to a tenth or a hundredth of a million), and reading the
   *      text back gives the same euros.
   */
  it.each([
    [794000, "0.794"],
    [30000, "0.03"],
    [650000, "0.65"],
    [1000000, "1"],
    [1234567, "1.234567"],
    [12500000, "12.5"],
    [0, "0"],
  ])("writes %i euros as %s million and reads it back", (euros, text) => {
    expect(formatMillionsInput(euros)).toBe(text);
    expect(parseMillionsInput(text)).toBe(euros);
  });

  /**
   * Given any whole number of euros up to a billion
   * When it goes through the input text and back
   * Then it comes back unchanged.
   */
  it("loses no euro on the way through the millions input", () => {
    for (const euros of [1, 999, 40001, 794001, 999999, 1000001, 123456789, 999999999]) {
      expect(parseMillionsInput(formatMillionsInput(euros))).toBe(euros);
    }
  });

  /**
   * Given text that is not an amount
   * When it is read as millions
   * Then there is no bid amount, and an empty or missing fee writes an empty field.
   */
  it("reads no amount from text that is none", () => {
    expect(parseMillionsInput("")).toBeNull();
    expect(parseMillionsInput("abc")).toBeNull();
    expect(formatMillionsInput(null)).toBe("");
    expect(formatMillionsInput(Number.NaN)).toBe("");
  });

  /**
   * Given an amount typed in the bid input (millions)
   * When an arrow key steps it
   * Then it moves by a tenth of a million (100,000 euros) from the exact amount, never below
   *      nothing, and a missing amount counts as nothing.
   */
  it.each([
    ["2", 1, "2.1"],
    ["0.03", 1, "0.13"],
    ["1.234567", 1, "1.334567"],
    ["2", -1, "1.9"],
    ["0.03", -1, "0"],
    ["0", -1, "0"],
    ["", 1, "0.1"],
    ["abc", 1, "0.1"],
  ] as const)("steps %j by %i to %s", (text, direction, expected) => {
    expect(stepMillionsInput(text, direction)).toBe(expected);
  });

  /**
   * Given text whose millions are finite but whose euros are not (1e303 million is Infinity euros),
   *       or too many to count exactly
   * When it is read as millions
   * Then there is no amount, so it is never submitted; a large amount that is exact still reads.
   */
  it.each(["1e303", "1e10", "9e9", "-1e303"])("reads no amount from %s", (text) => {
    expect(parseMillionsInput(text)).toBeNull();
  });

  it("still reads a large amount it can count to the euro, up to a million million", () => {
    expect(parseMillionsInput("5000")).toBe(5_000_000_000);
    expect(parseMillionsInput("1000000")).toBe(1_000_000_000_000);
    expect(parseMillionsInput("1000001")).toBeNull();
  });
});
