import { afterAll, beforeAll, expect, it } from "vitest";
import { resolveMessage } from "../utils/backendI18n";
import i18n, { changeAppLanguage, i18nReady } from "./index";
import { LOCALE_FILES, localeValue } from "./i18nTestHelpers";

/** Given the substitution table, when hearing a score, then its name agrees with the column and tooltip. */
it.each(Object.entries(LOCALE_FILES))(
  "uses one morale term for substitutions in %s",
  (_code, locale) => {
    const label = localeValue(locale, "common.morale");
    expect(localeValue(locale, "substitutions.moraleColumn")).toBe(label);
    expect(localeValue(locale, "substitutions.moraleValue")).toContain(label);
  },
);

beforeAll(async () => {
  await i18nReady;
});
afterAll(async () => {
  await changeAppLanguage("en");
});

function weeklyReport(mood: string) {
  return resolveMessage({
    id: "mood_report_2026-08-03",
    subject: "",
    body: "",
    sender: "",
    sender_role: "",
    date: "2026-08-03",
    read: false,
    category: "PlayerMorale",
    priority: "Low",
    actions: [],
    context: { team_id: null, player_id: null, fixture_id: null, match_result: null },
    subject_key: "be.msg.moodReport.subject",
    body_key: "be.msg.moodReport.body",
    i18n_params: { mood, avgMorale: "71", highCount: "1", lowCount: "2", total: "20" },
  });
}

const reports = [
  ["es", "Moral: ", "Moral general: ", "Buena", "Desigual"],
  ["pt", "Avaliação do moral: ", "Avaliação geral do moral: ", "Boa", "Mista"],
  ["pt-BR", "Avaliação do moral: ", "Avaliação geral do moral: ", "Boa", "Mista"],
  ["fr", "Moral : ", "Moral général : ", "Bon", "Mitigé"],
] as const;

/** Given a new weekly report, when read in the chosen language, then the subject and body agree with the level. */
it.each(reports)("agrees with the current level in %s", async (code, subject, body, good) => {
  await changeAppLanguage(code);
  const report = weeklyReport("tactics.moraleLevels.good");
  expect(report.subject).toContain(subject + good);
  expect(report.body).toContain(body + good);
});

/** Given a saved Mixed report, when reopened, then the original mood survives even at a score now graded Good. */
it.each(reports)("preserves saved mood in %s", async (code, subject, body, _good, mixed) => {
  await changeAppLanguage(code);
  const report = weeklyReport("common.moods.mixed");
  expect(report.subject).toContain(subject + mixed);
  expect(report.body).toContain(body + mixed);
  expect(report.body).toContain("71");
});

/** Given the Portuguese training average, when paired with Boa, then its heading uses the feminine noun média. */
it.each(["pt", "pt-BR"])("pairs the training average with Boa in %s", async (code) => {
  await changeAppLanguage(code);
  expect(i18n.t("training.avgMorale")).toBe("Média do moral");
  expect(i18n.t("tactics.moraleLevels.good")).toBe("Boa");
});
