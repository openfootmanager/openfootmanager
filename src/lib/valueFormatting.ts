import i18n from "i18next";
import { useSettingsStore, type AppSettings } from "../store/settingsStore";
import { useGameStore } from "../store/gameStore";

function getFormattingSettings(): {
  currency: ReturnType<typeof useSettingsStore.getState>["currency"];
  language: AppSettings["language"];
} {
  const { settings, currency } = useSettingsStore.getState();
  return {
    currency,
    language: settings.language || "en",
  };
}

/**
 * Age as of the current in-game date (falls back to the real-world date when
 * no game is loaded). Previously hardcoded to `2026 - birth year`, which froze
 * every displayed age at the starting season as the game clock advanced.
 */
export function calcAge(dob: string): number {
  const gameDate = useGameStore.getState().gameState?.clock?.current_date;
  const asOfDate = gameDate ?? localDateIso();
  return calcAgeOnDate(dob, asOfDate);
}

/** The player's own calendar day as YYYY-MM-DD; `toISOString` is the UTC day, which near midnight is another one. */
export function localDateIso(now: Date = new Date()): string {
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

export function calcAgeOnDate(dob: string, asOfDate: string): number {
  const birthDate = new Date(dob);
  const currentDate = new Date(asOfDate);

  if (Number.isNaN(birthDate.getTime())) {
    // Naive year difference, mirroring the old fallback behavior
    // (NaN in, NaN out) without re-entering calcAge.
    return new Date().getUTCFullYear() - birthDate.getUTCFullYear();
  }
  if (Number.isNaN(currentDate.getTime())) {
    // Valid DOB but unusable reference date: keep the birthday-aware
    // logic, anchored to the real-world date.
    return calcAgeOnDate(dob, new Date().toISOString().slice(0, 10));
  }

  let age = currentDate.getUTCFullYear() - birthDate.getUTCFullYear();
  const birthMonth = birthDate.getUTCMonth();
  const birthDay = birthDate.getUTCDate();

  if (
    currentDate.getUTCMonth() < birthMonth ||
    (currentDate.getUTCMonth() === birthMonth && currentDate.getUTCDate() < birthDay)
  ) {
    age -= 1;
  }

  return age;
}

/**
 * Intl places the symbol, groups the digits and picks the compact units the way the player's
 * language does. The amount is already in the display currency; `presentMoney` converts first.
 */
function formatInDisplayCurrency(
  displayAmount: number,
  options: Pick<
    Intl.NumberFormatOptions,
    "notation" | "maximumFractionDigits" | "maximumSignificantDigits"
  >,
): string {
  const { currency, language } = getFormattingSettings();

  return new Intl.NumberFormat(language, {
    style: "currency",
    currency: currency.code,
    currencyDisplay: "narrowSymbol",
    minimumFractionDigits: 0,
    ...options,
  }).format(displayAmount === 0 ? 0 : displayAmount);
}

/**
 * The amount in the player's chosen currency that a stored base-currency amount is worth. This is
 * the one place a stored amount becomes a shown one; every formatter and every money input goes
 * through it.
 */
export function baseMoneyToDisplay(baseAmount: number): number {
  const { currency } = getFormattingSettings();
  return Math.sign(baseAmount) * Math.round(Math.abs(baseAmount) * currency.exchange_rate);
}

/**
 * The stored base-currency amount a figure in the player's chosen currency stands for. A money
 * input shows the chosen currency, so what the player types has to come back through here before
 * the backend sees it (#1489).
 */
export function displayMoneyToBase(displayAmount: number): number {
  const { currency } = getFormattingSettings();
  const rate = currency.exchange_rate;
  if (!Number.isFinite(rate) || rate <= 0) {
    return displayAmount;
  }
  return Math.sign(displayAmount) * Math.round(Math.abs(displayAmount) / rate);
}

/** An amount already in the chosen currency (typed into an input), shown exactly and unconverted. */
export function formatDisplayMoney(displayAmount: number): string {
  return formatInDisplayCurrency(displayAmount, { maximumFractionDigits: 0 });
}

/**
 * A money input's prefilled text and the stored amount it came from. Rounding a stored amount into
 * the display currency and back can land one unit away, so an input the manager has not touched
 * sends the stored amount itself rather than the round trip.
 */
export interface PrefilledMoney {
  text: string;
  baseAmount: number;
}

/** The text a money input opens with, and the stored amount that text stands for. */
export function prefillMoney(
  baseAmount: number,
  format: (displayAmount: number) => string,
): PrefilledMoney {
  return { text: format(baseMoneyToDisplay(baseAmount)), baseAmount };
}

/** The stored amount an input stands for: the prefill's own when the text is untouched. */
export function baseAmountForInput(
  text: string,
  prefilled: PrefilledMoney | null,
  parse: (text: string) => number | null,
): number | null {
  const typed = parse(text);
  if (typed === null) {
    return null;
  }
  if (prefilled !== null && prefilled.text === text) {
    return prefilled.baseAmount;
  }
  return displayMoneyToBase(typed);
}

/** The symbol the chosen currency is written with in the player's language, for an input label. */
export function displayCurrencySymbol(): string {
  const { currency, language } = getFormattingSettings();
  const part = new Intl.NumberFormat(language, {
    style: "currency",
    currency: currency.code,
    currencyDisplay: "narrowSymbol",
  })
    .formatToParts(0)
    .find((candidate) => candidate.type === "currency");
  return part?.value ?? currency.code;
}

/** A display amount as a whole-number money input value. */
export function formatWholeMoneyInput(displayAmount: number): string {
  return String(Math.round(displayAmount));
}

/** A whole-number money input's text as a display amount, or null when it is no amount. */
export function parseWholeMoneyInput(text: string): number | null {
  if (text.trim() === "") {
    return null;
  }
  const amount = Number(text);
  return Number.isFinite(amount) ? amount : null;
}

function presentMoney(
  value: number,
  options: Pick<
    Intl.NumberFormatOptions,
    "notation" | "maximumFractionDigits" | "maximumSignificantDigits"
  >,
): string {
  return formatInDisplayCurrency(baseMoneyToDisplay(value), options);
}
export function formatExactMoney(value: number): string {
  return presentMoney(value, { maximumFractionDigits: 0 });
}

/**
 * How many decimals a compact amount keeps. Languages whose units step by a thousand (K, M) keep
 * the established rule: thousands whole, millions to one decimal. A language whose unit steps by
 * ten thousand (万) would lose a fifth of €12,345 that way, so it keeps one decimal until the
 * number in front of the unit reaches three digits.
 */
function compactFractionDigits(amount: number, language: string): number {
  if (amount === 0) return 0;
  const digits = new Intl.NumberFormat(language, { notation: "compact", maximumFractionDigits: 3 })
    .formatToParts(amount)
    .filter((part) => part.type === "integer" || part.type === "fraction");
  const integer = digits.filter((part) => part.type === "integer").map((part) => part.value);
  const fraction = digits.filter((part) => part.type === "fraction").map((part) => part.value);
  const scaled = Number(`${integer.join("")}.${fraction.join("") || "0"}`);
  const unitExponent = Math.round(Math.log10(amount / scaled));

  if (unitExponent % 3 === 0) {
    return amount >= 1_000_000 ? 1 : 0;
  }
  return scaled < 100 ? 1 : 0;
}

export function formatVal(value: number): string {
  const { language } = getFormattingSettings();
  const converted = Math.abs(baseMoneyToDisplay(value));

  return presentMoney(value, {
    notation: "compact",
    maximumFractionDigits: compactFractionDigits(converted, language),
  });
}

/** A figure the club may see, or the range it falls in when `upTo` names the top of one. */
export function formatFigureOrRange(
  figure: number,
  upTo: number | null | undefined,
  format: (figure: number) => string,
): string {
  return upTo == null || upTo === figure ? format(figure) : `${format(figure)}–${format(upTo)}`;
}

/**
 * A player's market value as the club may see it: the figure, or the range it falls in when the
 * club does not know him (`upTo`, the wire's `market_value_to`).
 */
export function formatMarketValue(
  value: number,
  upTo: number | null | undefined,
  format: (amount: number) => string = formatVal,
): string {
  return formatFigureOrRange(value, upTo, format);
}

/**
 * Compact when compact says it all, exact when it would not: 1,250,000 is 1.25M and 1,700 is 1.7K
 * (three significant digits or fewer, nothing lost), while 800,001 stays 800,001 rather than
 * becoming 800K. For the lines of the inbox and the news, where a figure is read in passing but
 * must never be a rounded one (`formatVal` shows a 1.25M offer as 1.3M). `whenLossy: "round"` is for
 * an amount that is itself already a rounded figure (a compact string saved in an old message),
 * where an exact figure would claim precision the number never had.
 */
export function formatPreciseCompact(
  value: number,
  whenLossy: "exact" | "round" = "exact",
): string {
  const converted = baseMoneyToDisplay(value);
  const compactSaysItAll = Number(converted.toPrecision(3)) === converted;

  return compactSaysItAll || whenLossy === "round"
    ? presentMoney(value, { notation: "compact", maximumSignificantDigits: 3 })
    : formatExactMoney(value);
}

/** Exact on the surfaces where a decision is made, compact in tiles and list columns. */
export type MoneyPrecision = "exact" | "compact";

/** The per-week unit, from the active language; "/wk" only before i18n has started. */
function weeklyUnit(): string {
  const unit = i18n.isInitialized ? i18n.t("finances.perWeekSuffix", { defaultValue: "/wk" }) : "";
  return unit || "/wk";
}

/** Puts the weekly unit on an already formatted amount, for the signed figures a caller builds itself. */
export function formatWeeklyAmount(formattedAmount: string): string {
  return `${formattedAmount}${weeklyUnit()}`;
}

/**
 * A weekly wage. Stored wages are weekly, so there is no annual counterpart: the unit belongs to
 * the formatter, and no caller fetches or drills it.
 */
export function formatWeeklyWage(weeklyWage: number, precision: MoneyPrecision = "exact"): string {
  return formatWeeklyAmount(
    precision === "exact" ? formatExactMoney(weeklyWage) : formatVal(weeklyWage),
  );
}

/** A weekly wage the club can tell exactly, or the range it falls in, with the unit once. */
export function formatWeeklyWageOrRange(
  weeklyWage: number,
  upTo: number | null | undefined,
): string {
  return formatWeeklyAmount(formatFigureOrRange(weeklyWage, upTo, formatExactMoney));
}
