import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { useSettingsStore } from "../store/settingsStore";
import {
  baseAmountForInput,
  baseMoneyToDisplay,
  displayCurrencySymbol,
  displayMoneyToBase,
  formatDisplayMoney,
  prefillMoney,
} from "./valueFormatting";

const SUPPORTED_CURRENCIES = {
  EUR: { code: "EUR", symbol: "€", exchange_rate: 1 },
  GBP: { code: "GBP", symbol: "£", exchange_rate: 0.86 },
  USD: { code: "USD", symbol: "$", exchange_rate: 1.08 },
} as const;

const speak = (language: string, currency: "EUR" | "GBP" | "USD" = "EUR") =>
  useSettingsStore.setState((state) => ({
    settings: { ...state.settings, language, currency },
    currency: SUPPORTED_CURRENCIES[currency],
    supportedCurrencies: SUPPORTED_CURRENCIES,
  }));

describe("money typed into an input", () => {
  beforeEach(() => speak("en"));
  afterEach(() => speak("en"));

  /**
   * Given a player on euros
   * When a stored amount is put into an input and the typed amount is sent back
   * Then nothing is converted: euros are the currency the game stores.
   */
  it("leaves euros alone", () => {
    expect(baseMoneyToDisplay(1_500_000)).toBe(1_500_000);
    expect(displayMoneyToBase(1_500_000)).toBe(1_500_000);
  });

  /**
   * Given a player who chose pounds
   * When a stored €1,500,000 is put into an input
   * Then it reads £1,290,000, and sending that typed figure back is the stored amount again.
   */
  it("puts a stored amount into the chosen currency, and takes it back", () => {
    speak("en", "GBP");

    expect(baseMoneyToDisplay(1_500_000)).toBe(1_290_000);
    expect(displayMoneyToBase(1_290_000)).toBe(1_500_000);
  });

  /**
   * Given a player who chose pounds and types £1,000,000
   * When the amount is sent to the backend
   * Then it is the euros that buys, not the typed figure: the backend stores euros.
   */
  it("sends the base amount a typed display figure buys", () => {
    speak("en", "GBP");

    expect(displayMoneyToBase(1_000_000)).toBe(1_162_791);
  });

  /**
   * Given a player who chose dollars and types $1,000,000
   * When the amount is sent to the backend
   * Then the rate divides, not multiplies: $1.08 buys one euro.
   */
  it("divides by a rate above one", () => {
    speak("en", "USD");

    expect(displayMoneyToBase(1_080_000)).toBe(1_000_000);
  });

  /**
   * Given a typed display figure
   * When the dialog echoes it back
   * Then it is shown in the chosen currency and the player's language, unconverted: an echo that
   *      converted would answer with a different number.
   */
  it("echoes a typed figure without converting it", () => {
    speak("en", "GBP");

    expect(formatDisplayMoney(1_000_000)).toBe("£1,000,000");
  });

  /**
   * Given a stored €1,004 and pounds
   * When the prefilled text is submitted untouched
   * Then the stored amount is sent exactly: €1,004 reads £863, and £863 converts back to €1,003.
   */
  it("keeps a prefilled amount exact when it is not touched", () => {
    speak("en", "GBP");
    const format = (amount: number) => String(Math.round(amount));
    const parse = (text: string) => (text === "" ? null : Number(text));

    const prefilled = prefillMoney(1_004, format);

    expect(prefilled.text).toBe("863");
    expect(baseAmountForInput(prefilled.text, prefilled, parse)).toBe(1_004);
  });

  /**
   * Given a prefilled £863 and a manager who types £900
   * When the amount is sent
   * Then the typed figure is converted, not the prefill's: £900 is €1,047.
   */
  it("converts an amount the manager edited", () => {
    speak("en", "GBP");
    const format = (amount: number) => String(Math.round(amount));
    const parse = (text: string) => (text === "" ? null : Number(text));

    const prefilled = prefillMoney(1_004, format);

    expect(baseAmountForInput("900", prefilled, parse)).toBe(1_047);
    expect(baseAmountForInput("", prefilled, parse)).toBeNull();
  });

  /**
   * Given a language that writes the symbol after the number
   * When the label names the currency
   * Then the symbol is the same one the formatted amounts use.
   */
  it("names the symbol the amounts are shown with", () => {
    speak("de", "GBP");
    expect(displayCurrencySymbol()).toBe("£");

    speak("en", "USD");
    expect(displayCurrencySymbol()).toBe("$");

    speak("en", "EUR");
    expect(displayCurrencySymbol()).toBe("€");
  });
});
