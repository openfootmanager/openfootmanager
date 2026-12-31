import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import resourcesToBackend from "i18next-resources-to-backend";
import {
  looksLikeTranslationKey,
  provideTopLevelNamespaces,
  reportMissingKey,
} from "./missingKeys";

export const SUPPORTED_LANGUAGES = [
  { code: "en", labelKey: "settings.languages.en" },
  { code: "es", labelKey: "settings.languages.es" },
  { code: "pt", labelKey: "settings.languages.pt" },
  { code: "fr", labelKey: "settings.languages.fr" },
  { code: "de", labelKey: "settings.languages.de" },
  { code: "it", labelKey: "settings.languages.it" },
  { code: "ru", labelKey: "settings.languages.ru" },
  { code: "pt-BR", labelKey: "settings.languages.ptBR" },
  { code: "zh-CN", labelKey: "settings.languages.zhCN" },
  { code: "cs", labelKey: "settings.languages.cs" },
  { code: "tr", labelKey: "settings.languages.tr" },
  { code: "id", labelKey: "settings.languages.id" },
] as const;

/** A language code the game ships, as named in `SUPPORTED_LANGUAGES`. */
export type SupportedLanguageCode = (typeof SUPPORTED_LANGUAGES)[number]["code"];

const SUPPORTED_CODES = new Map(
  SUPPORTED_LANGUAGES.map((language) => [language.code.toLowerCase(), language.code]),
);

const SIMPLIFIED_CHINESE_LOCALES = new Set(["zh", "zh-cn", "zh-sg", "zh-my"]);

type TranslationResource = Record<string, unknown>;

const localeModules = import.meta.glob<{ default: TranslationResource }>("./locales/*.json");

const SUPPORTED_LANGUAGE_CODES = SUPPORTED_LANGUAGES.map(({ code }) => code);

function localeModulePath(language: string): string {
  return `./locales/${language}.json`;
}

function localeBackendLoader(language: string): Promise<TranslationResource> {
  const resolvedLanguage = resolveSupportedLanguage(language);
  const loader = localeModules[localeModulePath(resolvedLanguage)];

  if (!loader) {
    return Promise.reject(new Error(`Unsupported locale module: ${resolvedLanguage}`));
  }

  return loader().then((module) => module.default);
}

/** The language the game ships for `locale`, a region or script of it included; none if it ships none. */
export function findSupportedLanguage(locale: string): SupportedLanguageCode | undefined {
  const normalized = locale.trim().replace(/_/g, "-").toLowerCase();
  const exactMatch = SUPPORTED_CODES.get(normalized);
  if (exactMatch) return exactMatch;

  if (SIMPLIFIED_CHINESE_LOCALES.has(normalized) || normalized.startsWith("zh-hans")) {
    return "zh-CN";
  }

  const base = normalized.split("-")[0];
  return SUPPORTED_CODES.get(base);
}

export function resolveSupportedLanguage(locale: string): string {
  return findSupportedLanguage(locale) ?? "en";
}

/**
 * Detect the best initial language from the runtime locale.
 *
 * Browser environments: uses `navigator.language` (for example: "pt-BR", "es-419", "en-US").
 * Non-browser environments (SSR/tests/Node): falls back to `"en"` when `navigator`
 * is unavailable or does not expose a valid language string.
 *
 * Any provided locale is normalized and mapped by `resolveSupportedLanguage`,
 * which handles region/script variants and unsupported values.
 */
function detectInitialLanguage(): string {
  const navLanguage =
    typeof navigator !== "undefined" && typeof navigator.language === "string"
      ? navigator.language
      : "en";
  return resolveSupportedLanguage(navLanguage);
}

export async function changeAppLanguage(locale: string): Promise<string> {
  const resolvedLanguage = resolveSupportedLanguage(locale);
  await i18n.changeLanguage(resolvedLanguage);
  return resolvedLanguage;
}

// init emits the first languageChanged before either entry point renders.
i18n.on("languageChanged", (language) => {
  if (typeof document !== "undefined") {
    document.documentElement.lang = i18n.resolvedLanguage ?? language;
  }
});

export const i18nReady = i18n
  .use(resourcesToBackend(localeBackendLoader))
  .use(initReactI18next)
  .init({
    resources: {},
    partialBundledLanguages: true,
    supportedLngs: SUPPORTED_LANGUAGE_CODES,
    lng: detectInitialLanguage(),
    fallbackLng: "en",
    defaultNS: "translation",
    ns: ["translation", "pkgTranslations"],
    fallbackNS: "pkgTranslations",
    // Only dev builds and tests ask i18next to call the handler; a player's build is unchanged.
    saveMissing: import.meta.env.DEV,
    missingKeyHandler: (languages, _namespace, key, _fallbackValue, _updateMissing, options) => {
      // Before the locale has loaded every key is "missing"; that is loading, not a bug.
      if (!i18n.hasLoadedNamespace("translation")) return;
      // A caller that gives a default value chose what the player reads when the key is absent (a
      // backend name that is a key or plain prose). Without one, or with a default that is
      // itself a key (or the key), the player reads a raw key.
      const fallback = options?.defaultValue;
      const hidesTheKey =
        fallback === undefined ||
        fallback === key ||
        (typeof fallback === "string" && looksLikeTranslationKey(fallback));
      if (key === "" || !hidesTheKey) return;
      reportMissingKey(languages[0] ?? "", key);
    },
    interpolation: {
      escapeValue: false,
    },
    react: {
      useSuspense: false,
    },
  });

if (import.meta.env.DEV) {
  provideTopLevelNamespaces(
    () => new Set(Object.keys(i18n.getResourceBundle("en", "translation") ?? {})),
  );
}

export default i18n;
