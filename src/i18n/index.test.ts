import { afterAll, describe, expect, it } from "vitest";
import i18n, { changeAppLanguage, i18nReady, resolveSupportedLanguage } from "./index";

describe("resolveSupportedLanguage", () => {
  it("maps Simplified Chinese locale variants to zh-CN", () => {
    expect(resolveSupportedLanguage("zh")).toBe("zh-CN");
    expect(resolveSupportedLanguage("zh-CN")).toBe("zh-CN");
    expect(resolveSupportedLanguage("zh-Hans")).toBe("zh-CN");
    expect(resolveSupportedLanguage("zh-Hans-CN")).toBe("zh-CN");
    expect(resolveSupportedLanguage("ZH_hans_cn")).toBe("zh-CN");
  });

  it("keeps existing exact and base language matching behavior", () => {
    expect(resolveSupportedLanguage("PT-BR")).toBe("pt-BR");
    expect(resolveSupportedLanguage("ru-RU")).toBe("ru");
    expect(resolveSupportedLanguage("cs-CZ")).toBe("cs");
    expect(resolveSupportedLanguage("tr-TR")).toBe("tr");
    expect(resolveSupportedLanguage("es-419")).toBe("es");
    expect(resolveSupportedLanguage("en-US")).toBe("en");
  });

  it("falls back to English for unsupported locales", () => {
    expect(resolveSupportedLanguage("nl-NL")).toBe("en");
    expect(resolveSupportedLanguage("zh-Hant-TW")).toBe("en");
  });
});

describe("i18n lazy loading", () => {
  afterAll(async () => {
    await changeAppLanguage("en");
  });

  it("initializes with the active language resources instead of all locales", async () => {
    await i18nReady;

    expect(i18n.hasResourceBundle("en", "translation")).toBe(true);
    expect(i18n.hasResourceBundle("pt-BR", "translation")).toBe(false);
    expect(i18n.hasResourceBundle("zh-CN", "translation")).toBe(false);
  });

  it("loads a locale bundle on demand when the app language changes", async () => {
    await i18nReady;

    await changeAppLanguage("ru-RU");

    expect(i18n.language).toBe("ru");
    expect(i18n.hasResourceBundle("ru", "translation")).toBe(true);
  });
});

describe("page language", () => {
  afterAll(async () => {
    await changeAppLanguage("en");
  });

  /** Given a language alias, when settings apply it, then the page uses the shipped locale tag. */
  it("uses the resolved tag when the app changes language", async () => {
    await i18nReady;
    await changeAppLanguage("zh_Hans");
    expect(document.documentElement.lang).toBe("zh-CN");
  });

  /** Given the world editor, when it switches languages directly, then the page follows each switch. */
  it("tracks direct changes through i18next", async () => {
    await i18nReady;
    await i18n.changeLanguage("pt-BR");
    expect(document.documentElement.lang).toBe("pt-BR");
    await i18n.changeLanguage("cs");
    expect(document.documentElement.lang).toBe("cs");
  });
});
