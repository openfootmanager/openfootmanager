import { beforeAll, describe, expect, it } from "vitest";

import i18n, { i18nReady, type SupportedLanguageCode, SUPPORTED_LANGUAGES } from "../i18n";
import { createTeam } from "../test-utils/factories";
import { getTeamName, storedTeamLabel } from "./team";

const t = (key: string) => `[${key}]`;

/** What each language calls a player at no club, and a club the game cannot find. */
const NO_NAME_WORDS: Record<SupportedLanguageCode, { freeAgent: string; unknownClub: string }> = {
  en: { freeAgent: "Free Agent", unknownClub: "Unknown club" },
  es: { freeAgent: "Agente Libre", unknownClub: "Club desconocido" },
  pt: { freeAgent: "Agente Livre", unknownClub: "Clube desconhecido" },
  fr: { freeAgent: "Agent Libre", unknownClub: "Club inconnu" },
  de: { freeAgent: "Vereinslos", unknownClub: "Unbekannt" },
  it: { freeAgent: "Svincolato", unknownClub: "Club sconosciuto" },
  ru: { freeAgent: "Свободный агент", unknownClub: "Неизвестный клуб" },
  "pt-BR": { freeAgent: "Agente Livre", unknownClub: "Clube desconhecido" },
  "zh-CN": { freeAgent: "自由球员", unknownClub: "未知俱乐部" },
  cs: { freeAgent: "Volný hráč", unknownClub: "Neznámý klub" },
  tr: { freeAgent: "Boşta", unknownClub: "Bilinmeyen" },
  id: { freeAgent: "Agen Bebas", unknownClub: "Klub tidak dikenal" },
};
const LANGUAGES = SUPPORTED_LANGUAGES.map(({ code }) => code);

describe("getTeamName", () => {
  const teams = [createTeam({ id: "t1", name: "Alpha FC" })];

  beforeAll(async () => {
    await i18nReady;
    await i18n.loadLanguages(LANGUAGES);
  });

  /**
   * Given the id of a club in the list
   * When it is named
   * Then it is the club's own name.
   */
  it("gives the name of the club with the id", () => {
    expect(getTeamName(teams, "t1", t)).toBe("Alpha FC");
  });

  /**
   * Given no club id (a player at no club), as null or as an empty text
   * When it is named in each language the game ships
   * Then it is that language's "free agent".
   */
  it.each(LANGUAGES)("words no club as a free agent in %s", (language) => {
    const { freeAgent } = NO_NAME_WORDS[language];
    expect(getTeamName(teams, null, i18n.getFixedT(language))).toBe(freeAgent);
    expect(getTeamName(teams, "", i18n.getFixedT(language))).toBe(freeAgent);
  });

  /**
   * Given an id no club has
   * When it is named in each language the game ships
   * Then it is that language's words for a club nobody knows.
   */
  it.each(LANGUAGES)("words a club that cannot be found as unknown in %s", (language) => {
    expect(getTeamName(teams, "t999", i18n.getFixedT(language))).toBe(
      NO_NAME_WORDS[language].unknownClub,
    );
  });
});

describe("storedTeamLabel", () => {
  /**
   * Given a stored name that says "no club": nothing, the English literal an older save wrote,
   *      or the free-agent key a news article carries
   * When it is labelled
   * Then it is the translated "free agent".
   */
  it.each(["", "  ", "Free Agent", "common.freeAgent"])("words %j as a free agent", (stored) => {
    expect(storedTeamLabel(stored, t)).toBe("[common.freeAgent]");
  });

  it("words a missing name as a free agent", () => {
    expect(storedTeamLabel(undefined, t)).toBe("[common.freeAgent]");
    expect(storedTeamLabel(null, t)).toBe("[common.freeAgent]");
  });

  /**
   * Given a club's name (a package can author a historical club by name alone)
   * When it is labelled
   * Then the name stays.
   */
  it("keeps a club's name", () => {
    expect(storedTeamLabel("Juventus", t)).toBe("Juventus");
  });
});
