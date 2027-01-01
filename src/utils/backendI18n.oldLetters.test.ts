import { afterAll, beforeAll, describe, expect, it } from "vitest";

import { changeAppLanguage, i18nReady, SUPPORTED_LANGUAGES } from "../i18n";
import { LOCALE_FILES, localeValue } from "../i18n/i18nTestHelpers";
import { formatDate } from "../lib/dateFormatting";
import type { MessageData } from "../store/gameStore";
import { resolveMessage } from "./backendI18n";

// The two letters as v0.2.0 saved them (src-tauri/crates/db/tests/fixtures/v0.2.0-save): keys and
// params, and no text of their own. v0.2.0 picked one of a few wordings, the number in the key.

function welcomeLetter(wording: number): MessageData {
  return {
    id: "welcome_1",
    subject: "",
    body: "",
    sender: "",
    sender_role: "",
    date: "2026-07-01T00:00:00+00:00",
    read: false,
    category: "Welcome",
    priority: "High",
    actions: [
      {
        id: "review_squad",
        label: "",
        action_type: { NavigateTo: { route: "/dashboard?tab=Squad" } },
        resolved: false,
        label_key: "be.msg.welcome.actionReview",
      },
      {
        id: "ack_welcome",
        label: "",
        action_type: "Acknowledge",
        resolved: false,
        label_key: "be.msg.welcome.actionThank",
      },
    ],
    context: { team_id: "club-1", player_id: null, fixture_id: null, match_result: null },
    subject_key: `be.msg.welcome.subject${wording}`,
    body_key: `be.msg.welcome.body${wording}`,
    sender_key: "be.sender.boardOfDirectors",
    sender_role_key: "be.role.chairman",
    i18n_params: { team: "Paris Étoile" },
  };
}

function scheduleLetter(wording: number): MessageData {
  return {
    id: "season_1",
    subject: "",
    body: "",
    sender: "",
    sender_role: "",
    date: "2026-07-01T00:00:00+00:00",
    read: false,
    category: "LeagueInfo",
    priority: "Normal",
    actions: [
      {
        id: "view_schedule",
        label: "",
        action_type: { NavigateTo: { route: "/dashboard?tab=Schedule" } },
        resolved: false,
        label_key: "be.msg.schedule.actionView",
      },
    ],
    context: { team_id: null, player_id: null, fixture_id: null, match_result: null },
    subject_key: "be.msg.schedule.subject",
    body_key: `be.msg.schedule.body${wording}`,
    sender_key: "be.sender.leagueOffice",
    sender_role_key: "be.role.competitionSecretary",
    i18n_params: { league: "Premier Division", start: "July 31, 2026" },
  };
}

/** The language's own text, so English standing in for a missing one does not pass. */
function textIn(language: string, key: string, params: Record<string, string> = {}): string {
  const text = localeValue(LOCALE_FILES[language], key);
  if (typeof text !== "string" || text.trim() === "") {
    throw new Error(`${language} has no text for ${key}`);
  }
  return text.replace(/\{\{(\w+)\}\}/g, (slot: string, name: string) => params[name] ?? slot);
}

/** What the player reads of a letter: its words and the words on its buttons. */
function wordsOf(letter: MessageData) {
  const { subject, body, sender, sender_role, actions } = resolveMessage(letter);
  return { subject, body, sender, sender_role, buttons: actions.map((action) => action.label) };
}

const LANGUAGES = SUPPORTED_LANGUAGES.map((language) => language.code);

beforeAll(async () => {
  await i18nReady;
});

afterAll(async () => {
  await changeAppLanguage("en");
});

describe("the letters a career from v0.2.0 still holds (#1892)", () => {
  /**
   * Given a career saved in v0.2.0 with its welcome letter, in any of its three wordings
   * When the letter is opened in each language
   * Then it shows its subject, its text with the club's name and both buttons in that language.
   */
  it.each(LANGUAGES)("shows the welcome letter and both its buttons in %s", async (language) => {
    await changeAppLanguage(language);
    const params = { team: "Paris Étoile" };

    for (const wording of [0, 1, 2]) {
      const words = wordsOf(welcomeLetter(wording));

      expect(words).toEqual({
        subject: textIn(language, `be.msg.welcome.subject${wording}`, params),
        body: textIn(language, `be.msg.welcome.body${wording}`, params),
        sender: textIn(language, "be.sender.boardOfDirectors"),
        sender_role: textIn(language, "be.role.chairman"),
        buttons: [
          textIn(language, "be.msg.welcome.actionReview"),
          textIn(language, "be.msg.welcome.actionThank"),
        ],
      });
      expect(words.subject).toContain("Paris Étoile");
      expect(words.body).not.toContain("{{");
    }
  });

  /**
   * Given the same career with its season schedule letter, in either of its two wordings
   * When the letter is opened in each language
   * Then it shows its subject, its text with the league and the first day, and its button.
   */
  it.each(LANGUAGES)("shows the season schedule letter and its button in %s", async (language) => {
    await changeAppLanguage(language);
    const params = { league: "Premier Division", start: formatDate("2026-07-31", language) };

    for (const wording of [0, 1]) {
      const words = wordsOf(scheduleLetter(wording));

      expect(words).toEqual({
        subject: textIn(language, "be.msg.schedule.subject"),
        body: textIn(language, `be.msg.schedule.body${wording}`, params),
        sender: textIn(language, "be.sender.leagueOffice"),
        sender_role: textIn(language, "be.role.competitionSecretary"),
        buttons: [textIn(language, "be.msg.schedule.actionView")],
      });
      expect(words.body).toContain("Premier Division");
      expect(words.body).not.toContain("{{");
    }
  });

  /**
   * Given the schedule letter, whose first day v0.2.0 saved in English words ("July 31, 2026")
   * When it is opened in English, in German and in Chinese
   * Then the day is written as that language writes every other date in the game.
   */
  it.each([
    ["en", "The season kicks off on 31 July 2026."],
    ["de", "Die Saison beginnt am 31. Juli 2026."],
    ["zh-CN", "2026年7月31日"],
  ])("writes the schedule letter's first day in %s", async (language, expected) => {
    await changeAppLanguage(language);

    const { body } = resolveMessage(scheduleLetter(0));

    expect(body).toContain(expected);
    expect(body).not.toContain("July 31");
  });
});
