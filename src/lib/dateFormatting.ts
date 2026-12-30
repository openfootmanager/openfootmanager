import type { SupportedLanguageCode } from "../i18n";
import { useSettingsStore } from "../store/settingsStore";

/**
 * The BCP-47 tag `Intl` should use for each language we ship.
 *
 * Typed against the language registry, so adding a locale to
 * `SUPPORTED_LANGUAGES` without deciding its date format is a compile error.
 * It was keyed on `zh` while the registry says `zh-CN`, and had no entry for
 * `ru`, `pt-BR` or `id` — none of which showed, because the lookup falls back
 * to the raw code and every one of those happens to be a usable tag on its own.
 * The next language may not be so lucky.
 */
const LANG_LOCALE: Record<SupportedLanguageCode, string> = {
  // Day-month-year, as the design boards write it (maintainer ruling, 11 Nov 2026): en-GB, not
  // en-US, which puts the month first.
  en: "en-GB",
  es: "es-ES",
  // Deliberately unchanged: `pt` mapped here before `pt-BR` was a separate
  // language, and correcting it to pt-PT would change dates for existing
  // Portuguese players. Worth deciding, but not inside a test-wiring change.
  pt: "pt-BR",
  "pt-BR": "pt-BR",
  fr: "fr-FR",
  de: "de-DE",
  it: "it-IT",
  ru: "ru-RU",
  "zh-CN": "zh-CN",
  cs: "cs-CZ",
  tr: "tr-TR",
  id: "id-ID",
};

export function getLocale(lang?: string): string {
  if (!lang) {
    return "en-GB";
  }
  return LANG_LOCALE[lang as SupportedLanguageCode] ?? lang;
}

function parseDateInput(dateStr: string): Date | null {
  const dateOnly = dateStr.substring(0, 10);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(dateOnly)) {
    return null;
  }
  const value = new Date(`${dateOnly}T12:00:00`);
  if (Number.isNaN(value.getTime())) {
    return null;
  }
  return value;
}

/**
 * Whether `text` is a real calendar day written `YYYY-MM-DD`, the one form the backend stores and a
 * package may hold. The round trip is the check: engines differ on 30 February, and some read it as
 * 2 March.
 */
export function isIsoDay(text: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(text)) return false;
  const day = new Date(`${text}T00:00:00Z`);
  return !Number.isNaN(day.getTime()) && day.toISOString().startsWith(text);
}

export function formatMatchDate(dateStr: string, locale?: string): string {
  const date = parseDateInput(dateStr);
  if (!date) {
    return dateStr;
  }
  const resolvedLocale = locale ?? useSettingsStore.getState().settings.language;
  return date.toLocaleDateString(getLocale(resolvedLocale), {
    weekday: "short",
    month: "short",
    day: "numeric",
  });
}

/**
 * A moment rather than a day: the date and the time of day, in the reader's time zone. For text
 * that must tell apart two things from one day, such as two copies of a career (#583). With
 * `seconds`, two copies within the same minute are told apart too.
 */
export function formatDateTime(timestamp: string, locale?: string, seconds = false): string {
  const moment = new Date(timestamp);
  if (Number.isNaN(moment.getTime())) {
    return timestamp;
  }
  return moment.toLocaleString(getLocale(locale), {
    dateStyle: "long",
    timeStyle: seconds ? "medium" : "short",
  });
}

export function formatDate(
  dateStr: string,
  locale?: string,
  opts?: Intl.DateTimeFormatOptions,
): string {
  const date = parseDateInput(dateStr);
  if (!date) {
    return dateStr;
  }
  return date.toLocaleDateString(
    getLocale(locale),
    opts || { year: "numeric", month: "long", day: "numeric" },
  );
}

export function formatDateFull(dateStr: string, locale?: string): string {
  const date = parseDateInput(dateStr);
  if (!date) {
    return dateStr;
  }
  return date.toLocaleDateString(getLocale(locale), {
    weekday: "long",
    year: "numeric",
    month: "long",
    day: "numeric",
  });
}

export function formatDateShort(dateStr: string, locale?: string): string {
  const date = parseDateInput(dateStr);
  if (!date) {
    return dateStr;
  }
  return date.toLocaleDateString(getLocale(locale), {
    month: "short",
    day: "numeric",
  });
}
