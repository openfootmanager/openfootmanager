import i18n, { findSupportedLanguage, SUPPORTED_LANGUAGES } from "../i18n";

const PKG_NS = "pkgTranslations";

/**
 * Apply extra translation bundles from a world package.
 *
 * Each call first clears all previously-registered package bundles so
 * keys from a previous game session do not leak into the current one.
 * Bundles are registered under the dedicated "pkgTranslations" namespace,
 * which i18next checks as a fallback after the built-in "translation"
 * namespace, keeping built-in keys untouched.
 *
 * Several bundles can be one language here ("en", "en-us"), and the last one added wins, so they
 * go in reverse order of their codes: the plain language beats its regions. The agent tools read
 * them in the same order (`package_text` in `competition_name.rs`). A language the game does not ship
 * is left out: shown as English, it would hide the package's English text.
 */
export function applyExtraTranslations(
  extra: Record<string, Record<string, unknown>> | undefined,
): void {
  for (const { code } of SUPPORTED_LANGUAGES) {
    i18n.removeResourceBundle(code, PKG_NS);
  }

  if (!extra) return;
  const plainLanguageLast = Object.entries(extra).sort(([a], [b]) => (a < b ? 1 : -1));
  for (const [rawLocale, bundle] of plainLanguageLast) {
    if (typeof bundle !== "object" || bundle === null || Array.isArray(bundle)) {
      continue;
    }
    const locale = findSupportedLanguage(rawLocale);
    if (!locale) continue;
    i18n.addResourceBundle(locale, PKG_NS, bundle, true, true);
  }
}
