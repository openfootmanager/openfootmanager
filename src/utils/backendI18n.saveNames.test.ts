import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../i18n";
import { saveDisplayName } from "./backendI18n";

// The real i18n instance: what is under test is how i18next resolves a career name the game
// stored as a key inside another key (#583).

/** How the app crate names a second career: the build's key, the name there, the play time. */
const FROM_NIGHTLY =
  "be.save.copiedFromNightly?name=Treble&played=2099-03-01T12%3A00%3A00%2B00%3A00";
const DEFAULT_NAME_FROM_STABLE =
  "be.save.copiedFromStable?name=be.save.defaultName%3Fmanager%3DJane%2520Doe&played=2099-03-01T12%3A00%3A00%2B00%3A00";

// The time of day is shown in the player's time zone: pinned, so the expected text holds
// wherever the suite runs.
beforeAll(() => {
  vi.stubEnv("TZ", "UTC");
});
afterAll(() => {
  vi.unstubAllEnvs();
});

beforeEach(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

describe("saveDisplayName: second careers", () => {
  /**
   * Given a career that arrived from the nightly build as a second career,
   * when its name is shown,
   * then it reads as its own name, the build it came from and when it was last played there.
   */
  it("names a second career with the build and the moment it came from", () => {
    expect(saveDisplayName(FROM_NIGHTLY)).toBe("Treble (nightly, 1 March 2099 at 12:00:00)");
  });

  /**
   * Given a career copied from the nightly build, played on there the same day and copied again,
   * when the two second careers' names are shown,
   * then they read differently: the time of day tells them apart.
   */
  it("tells apart two second careers from one day", () => {
    const evening = FROM_NIGHTLY.replace("T12%3A00", "T18%3A00");

    expect(saveDisplayName(evening)).toBe("Treble (nightly, 1 March 2099 at 18:00:00)");
    expect(saveDisplayName(evening)).not.toBe(saveDisplayName(FROM_NIGHTLY));
  });

  /**
   * Given two second careers of one career copied within the same minute,
   * when their names are shown,
   * then the seconds tell them apart.
   */
  it("tells apart two second careers copied within one minute", () => {
    const earlier = FROM_NIGHTLY.replace("T12%3A00%3A00", "T12%3A00%3A01");
    const later = FROM_NIGHTLY.replace("T12%3A00%3A00", "T12%3A00%3A50");

    expect(saveDisplayName(earlier)).toBe("Treble (nightly, 1 March 2099 at 12:00:01)");
    expect(saveDisplayName(later)).toBe("Treble (nightly, 1 March 2099 at 12:00:50)");
    expect(saveDisplayName(earlier)).not.toBe(saveDisplayName(later));
  });

  /**
   * Given a second career whose own name was the game's default, itself a key,
   * when its name is shown,
   * then the inner name is resolved too: no raw key reaches the screen.
   */
  it("resolves a default name inside a second career's name", () => {
    expect(saveDisplayName(DEFAULT_NAME_FROM_STABLE)).toBe(
      "Jane Doe's Career (stable, 1 March 2099 at 12:00:00)",
    );
  });

  /**
   * Given the player reading the game in French,
   * when a second career's name is shown,
   * then the whole name, the inner default name and the date, is in French.
   */
  it("names a second career in the player's language", async () => {
    await i18n.changeLanguage("fr");

    expect(saveDisplayName(DEFAULT_NAME_FROM_STABLE)).toBe(
      "Carrière de Jane Doe (version stable, 1 mars 2099 à 12:00:00)",
    );
  });
});
