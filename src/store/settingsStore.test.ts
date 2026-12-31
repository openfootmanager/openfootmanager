import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { type AppSettings, useSettingsStore } from "./settingsStore";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const DEFAULT_SETTINGS = {
  theme: "dark",
  language: "en",
  currency: "EUR",
  default_match_mode: "live",
  auto_save: true,
  match_speed: "normal",
  show_match_commentary: true,
  confirm_advance: false,
  continue_to_next_event: false,
  ui_scale: "normal",
  high_contrast: false,
  sidebar_width: "standard",
  sidebar_behaviour: "normal",
  sidebar_collapsed: false,
  skip_shootout_picker: false,
  list_view: "table",
  online_features: false,
  auto_update_check: false,
  auto_update_install: false,
  generate_player_portraits: true,
  squad_attribute_columns: [] as string[],
} as const;

const SUPPORTED_CURRENCIES = [
  { code: "EUR", symbol: "€", exchange_rate: 1 },
  { code: "GBP", symbol: "£", exchange_rate: 0.86 },
  { code: "USD", symbol: "$", exchange_rate: 1.08 },
] as const;

beforeEach(() => {
  vi.clearAllMocks();
  useSettingsStore.setState({
    settings: { ...DEFAULT_SETTINGS },
    currency: SUPPORTED_CURRENCIES[0],
    supportedCurrencies: {
      EUR: SUPPORTED_CURRENCIES[0],
      GBP: SUPPORTED_CURRENCIES[1],
      USD: SUPPORTED_CURRENCIES[2],
    },
    loaded: false,
  });
});

describe("useSettingsStore", () => {
  it("starts with default settings and an unloaded flag", () => {
    const state = useSettingsStore.getState();

    expect(state.settings).toEqual(DEFAULT_SETTINGS);
    expect(state.loaded).toBe(false);
  });

  /**
   * Given get_settings still in flight, and the player picks the cards view meanwhile
   * When the load answers with the view it read before the pick ("table")
   * Then the pick stands: the older answer does not flip the view back, and other settings come
   *      from the answer.
   */
  it("keeps a setting changed while the load was in flight", async () => {
    let answer: (value: unknown) => void = () => {};
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command !== "get_settings") return undefined;
      return new Promise((resolve) => {
        answer = resolve;
      });
    });

    const loading = useSettingsStore.getState().loadSettings();
    await useSettingsStore.getState().updateSettings({ list_view: "cards" });
    answer({
      settings: { language: "es", list_view: "table" },
      currency: SUPPORTED_CURRENCIES[0],
      supported_currencies: SUPPORTED_CURRENCIES,
    });
    await loading;

    expect(useSettingsStore.getState().settings.list_view).toBe("cards");
    expect(useSettingsStore.getState().settings.language).toBe("es");
  });

  /**
   * Given a load that finished, and then a setting is changed
   * When a later load answers with the old value
   * Then the answer is used: only a change made during that load is kept.
   */
  it("lets a later load replace a setting changed before it started", async () => {
    vi.mocked(invoke).mockResolvedValue(undefined);
    await useSettingsStore.getState().updateSettings({ list_view: "cards" });
    vi.mocked(invoke).mockResolvedValue({
      settings: { list_view: "table" },
      currency: SUPPORTED_CURRENCIES[0],
      supported_currencies: SUPPORTED_CURRENCIES,
    });

    await useSettingsStore.getState().loadSettings();

    expect(useSettingsStore.getState().settings.list_view).toBe("table");
  });

  it("loads settings from the backend and merges missing fields with defaults", async () => {
    vi.mocked(invoke).mockResolvedValue({
      settings: {
        language: "es",
        confirm_advance: true,
      },
      currency: SUPPORTED_CURRENCIES[0],
      supported_currencies: SUPPORTED_CURRENCIES,
    });

    await useSettingsStore.getState().loadSettings();

    expect(invoke).toHaveBeenCalledWith("get_settings");
    expect(useSettingsStore.getState().loaded).toBe(true);
    expect(useSettingsStore.getState().settings).toEqual({
      ...DEFAULT_SETTINGS,
      language: "es",
      confirm_advance: true,
    });
    expect(useSettingsStore.getState().currency).toEqual(SUPPORTED_CURRENCIES[0]);
  });

  it("falls back to default settings when loading fails", async () => {
    vi.mocked(invoke).mockRejectedValue(new Error("boom"));

    await useSettingsStore.getState().loadSettings();

    expect(useSettingsStore.getState().loaded).toBe(true);
    expect(useSettingsStore.getState().settings).toEqual(DEFAULT_SETTINGS);
    expect(useSettingsStore.getState().currency).toEqual(SUPPORTED_CURRENCIES[0]);
  });

  it("falls back to the default currency metadata when the selected currency is unsupported", async () => {
    vi.mocked(invoke).mockResolvedValue({
      settings: {
        currency: "GBP",
      },
      currency: SUPPORTED_CURRENCIES[0],
      supported_currencies: [SUPPORTED_CURRENCIES[0]],
    });

    await useSettingsStore.getState().loadSettings();

    expect(useSettingsStore.getState().settings.currency).toBe("GBP");
    expect(useSettingsStore.getState().currency).toEqual(SUPPORTED_CURRENCIES[0]);
  });

  it("optimistically merges updates and persists the merged settings", async () => {
    vi.mocked(invoke).mockResolvedValue(undefined);
    useSettingsStore.setState({
      settings: {
        ...DEFAULT_SETTINGS,
        language: "pt",
      },
      currency: SUPPORTED_CURRENCIES[0],
      loaded: true,
    });

    await useSettingsStore.getState().updateSettings({ currency: "USD", high_contrast: true });

    expect(useSettingsStore.getState().settings).toEqual({
      ...DEFAULT_SETTINGS,
      language: "pt",
      currency: "USD",
      high_contrast: true,
    });
    expect(invoke).toHaveBeenCalledWith("save_settings", {
      settings: {
        ...DEFAULT_SETTINGS,
        language: "pt",
        currency: "USD",
        high_contrast: true,
      },
    });
    expect(useSettingsStore.getState().currency).toEqual(SUPPORTED_CURRENCIES[2]);
  });

  it("rolls back the local update when saving fails and reports the error", async () => {
    const error = new Error("save failed");
    vi.mocked(invoke).mockRejectedValue(error);
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});

    useSettingsStore.setState({
      settings: {
        ...DEFAULT_SETTINGS,
        match_speed: "normal",
      },
      currency: SUPPORTED_CURRENCIES[0],
      loaded: true,
    });

    await useSettingsStore.getState().updateSettings({ match_speed: "fast" });

    expect(useSettingsStore.getState().settings.match_speed).toBe("normal");
    expect(useSettingsStore.getState().currency).toEqual(SUPPORTED_CURRENCIES[0]);
    expect(consoleError).toHaveBeenCalledWith("Failed to save settings:", error);

    consoleError.mockRestore();
  });
});

describe("overlapping saves", () => {
  beforeEach(() => {
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  function holdSaves(initial = useSettingsStore.getState().settings) {
    let disk = initial;
    let answerLoad: () => void;
    let failLoad: () => void;
    const saves: { succeed: () => void; fail: () => void }[] = [];
    vi.mocked(invoke).mockImplementation(async (command, args) => {
      if (command === "get_settings") {
        const settings = disk;
        return new Promise((resolve, reject) => {
          failLoad = () => reject(new Error("unreadable"));
          answerLoad = () =>
            resolve({
              settings,
              currency: SUPPORTED_CURRENCIES.find(({ code }) => code === settings.currency),
              supported_currencies: SUPPORTED_CURRENCIES,
            });
        });
      }
      if (command !== "save_settings") throw new Error(command);
      // Rust receives a copy of the whole file before the write finishes.
      const snapshot = { ...(args as { settings: AppSettings }).settings };
      return new Promise<void>((resolve, reject) => {
        saves.push({
          succeed: () => {
            disk = snapshot;
            resolve();
          },
          fail: () => reject(new Error("disk full")),
        });
      });
    });
    return { saves, read: () => disk, answerLoad: () => answerLoad(), failLoad: () => failLoad() };
  }

  /**
   * Given a view change followed by a text size change
   * When the view fails to save and the size succeeds
   * Then only the size changes, on screen and on disk.
   */
  it("undoes only the failed view change", async () => {
    const { saves, read } = holdSaves();
    const { updateSettings } = useSettingsStore.getState();
    const view = updateSettings({ list_view: "cards" });
    const size = updateSettings({ ui_scale: "large" });
    expect(useSettingsStore.getState().settings).toMatchObject({
      list_view: "cards",
      ui_scale: "large",
    });

    saves[0].fail();
    await view;
    const afterFailure = useSettingsStore.getState().settings;
    saves[1].succeed();
    await size;

    const expected = { ...DEFAULT_SETTINGS, ui_scale: "large" };
    expect(afterFailure).toEqual(expected);
    expect(useSettingsStore.getState().settings).toEqual(expected);
    expect(read()).toEqual(expected);
  });

  /**
   * Given two choices of text size
   * When the first save fails and the second succeeds
   * Then the newer choice stays visible throughout and reaches disk.
   */
  it("keeps a newer choice of the same setting", async () => {
    const { saves, read } = holdSaves();
    const { updateSettings } = useSettingsStore.getState();
    const first = updateSettings({ ui_scale: "large" });
    const second = updateSettings({ ui_scale: "small" });

    saves[0].fail();
    await first;
    const afterFailure = useSettingsStore.getState().settings.ui_scale;
    saves[1].succeed();
    await second;

    expect(afterFailure).toBe("small");
    expect(useSettingsStore.getState().settings.ui_scale).toBe("small");
    expect(read().ui_scale).toBe("small");
  });

  /**
   * Given two quick changes and a slow first write
   * When both saves succeed
   * Then the second waits its turn and the file holds both changes.
   */
  it("writes both changes to disk in order", async () => {
    const { saves, read } = holdSaves();
    const { updateSettings } = useSettingsStore.getState();
    const first = updateSettings({ list_view: "cards" });
    const settled = vi.fn();
    const second = updateSettings({ ui_scale: "large" }).then(settled);

    // Let an overlapping write finish first so an older file would win.
    const overlap = saves.length > 1;
    if (overlap) saves[1].succeed();
    saves[0].succeed();
    await first;
    // If both resolved together, the second callback may be just behind this continuation.
    await Promise.resolve();
    const settledEarly = settled.mock.calls.length;
    if (!overlap) saves[1].succeed();
    await second;

    expect(read()).toEqual({ ...DEFAULT_SETTINGS, list_view: "cards", ui_scale: "large" });
    expect(overlap).toBe(false);
    expect(settledEarly).toBe(0);
    expect(settled).toHaveBeenCalledOnce();
  });

  /**
   * Given a saved language and two quick replacements
   * When both saves fail
   * Then the screen returns to the saved language, never the unsaved first choice.
   */
  it("returns to the saved language when both saves fail", async () => {
    useSettingsStore.setState({ settings: { ...DEFAULT_SETTINGS, language: "de" } });
    const { saves, read } = holdSaves();
    const { updateSettings } = useSettingsStore.getState();
    const first = updateSettings({ language: "es" });
    const second = updateSettings({ language: "fr" });

    saves[0].fail();
    await first;
    saves[1].fail();
    await second;

    expect(read().language).toBe("de");
    expect(useSettingsStore.getState().settings).toEqual(read());
  });

  /**
   * Given a view change followed by a switch from pounds to dollars
   * When the view saves but the currency fails
   * Then the view stays saved and both the currency code and conversion return to pounds.
   */
  it("restores the currency after saving another setting", async () => {
    useSettingsStore.setState({
      settings: { ...DEFAULT_SETTINGS, currency: "GBP" },
      currency: SUPPORTED_CURRENCIES[1],
    });
    const { saves, read } = holdSaves();
    const { updateSettings } = useSettingsStore.getState();
    const view = updateSettings({ list_view: "cards" });
    const currency = updateSettings({ currency: "USD" });
    expect(useSettingsStore.getState().currency).toEqual(SUPPORTED_CURRENCIES[2]);

    saves[0].succeed();
    await view;
    saves[1].fail();
    await currency;

    expect(read()).toEqual({ ...DEFAULT_SETTINGS, currency: "GBP", list_view: "cards" });
    expect(useSettingsStore.getState().settings).toEqual(read());
    expect(useSettingsStore.getState().currency).toEqual(SUPPORTED_CURRENCIES[1]);
  });

  /**
   * Given a save started before the load tells us the saved language
   * When the load answers and then the save fails
   * Then the pending choice gives way to the loaded language.
   */
  it("undoes a failed save to the value learned during the write", async () => {
    const { saves, answerLoad } = holdSaves({ ...DEFAULT_SETTINGS, language: "de" });
    const loading = useSettingsStore.getState().loadSettings();
    const saving = useSettingsStore.getState().updateSettings({ language: "fr" });

    answerLoad();
    await loading;
    expect(useSettingsStore.getState().settings.language).toBe("fr");
    saves[0].fail();
    await saving;

    expect(useSettingsStore.getState().settings.language).toBe("de");
  });

  /**
   * Given German and pounds are saved, and a change to French is still being written
   * When a reload fails and then the save fails too
   * Then German and pounds stand, on screen and on disk.
   */
  it("keeps the saved settings when a reload and a save both fail", async () => {
    const saved = { ...DEFAULT_SETTINGS, language: "de", currency: "GBP" } as const;
    useSettingsStore.setState({ settings: saved, currency: SUPPORTED_CURRENCIES[1] });
    const { saves, read, failLoad } = holdSaves(saved);
    const saving = useSettingsStore.getState().updateSettings({ language: "fr" });
    const loading = useSettingsStore.getState().loadSettings();

    failLoad();
    await loading;
    expect(useSettingsStore.getState().settings).toEqual({ ...saved, language: "fr" });
    saves[0].fail();
    await saving;

    expect(useSettingsStore.getState().settings).toEqual(saved);
    expect(useSettingsStore.getState().currency).toEqual(SUPPORTED_CURRENCIES[1]);
    expect(read()).toEqual(saved);
  });

  /**
   * Given two choices made during a load
   * When the first saves, its replacement fails and the older load answers last
   * Then the first choice still stands.
   */
  it("keeps a choice saved during a load when its replacement fails", async () => {
    const { saves, read, answerLoad } = holdSaves({ ...DEFAULT_SETTINGS, language: "de" });
    const { loadSettings, updateSettings } = useSettingsStore.getState();
    const loading = loadSettings();
    const first = updateSettings({ language: "es" });
    const second = updateSettings({ language: "fr" });

    saves[0].succeed();
    await first;
    saves[1].fail();
    await second;
    const beforeLoad = useSettingsStore.getState().settings.language;
    answerLoad();
    await loading;

    expect(read().language).toBe("es");
    expect(beforeLoad).toBe("es");
    expect(useSettingsStore.getState().settings.language).toBe("es");
  });
});

describe("overlapping loads", () => {
  /** The answers `get_settings` is waiting to give, in the order it was asked. */
  function pendingLoads() {
    const answers: Array<(value: unknown) => void> = [];
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command !== "get_settings") return undefined;
      return new Promise((resolve) => {
        answers.push(resolve);
      });
    });
    return answers;
  }
  const stale = () => ({
    settings: { list_view: "table" },
    currency: SUPPORTED_CURRENCIES[0],
    supported_currencies: SUPPORTED_CURRENCIES,
  });

  /**
   * Given two screens asking for the settings while they are not loaded
   * When both call loadSettings
   * Then the backend is asked once and both calls settle with its one answer.
   */
  it("shares one request between overlapping loads", async () => {
    const answers = pendingLoads();

    const first = useSettingsStore.getState().loadSettings();
    const second = useSettingsStore.getState().loadSettings();
    answers[0](stale());
    await Promise.all([first, second]);

    expect(answers).toHaveLength(1);
    expect(useSettingsStore.getState().loaded).toBe(true);
  });

  /**
   * Given a load that has settled
   * When the settings are loaded again
   * Then the backend is asked again: only a load still in flight is shared.
   */
  it("fetches again for a load made after the last one settled", async () => {
    vi.mocked(invoke).mockResolvedValue(stale());

    await useSettingsStore.getState().loadSettings();
    await useSettingsStore.getState().loadSettings();

    expect(
      vi.mocked(invoke).mock.calls.filter(([command]) => command === "get_settings"),
    ).toHaveLength(2);
  });

  /**
   * Given a backend call that throws at once (not a rejected promise)
   * When the settings are loaded, and then loaded again
   * Then the first load settles with defaults and the second asks again: nothing is left stuck.
   */
  it("does not stay stuck on a load whose request throws at once", async () => {
    vi.mocked(invoke).mockImplementationOnce(() => {
      throw new Error("no bridge");
    });
    await useSettingsStore.getState().loadSettings();
    vi.mocked(invoke).mockResolvedValue({ ...stale(), settings: { language: "es" } });

    await useSettingsStore.getState().loadSettings();

    expect(useSettingsStore.getState().settings.language).toBe("es");
  });

  /**
   * Given two loads in flight, the first of which has answered
   * When the player changes a setting, and then the second load answers with the older value
   * Then the change stands.
   */
  it("keeps a change made after the first of two overlapping loads answers", async () => {
    const answers = pendingLoads();

    const first = useSettingsStore.getState().loadSettings();
    const second = useSettingsStore.getState().loadSettings();
    answers[0](stale());
    await first;
    await useSettingsStore.getState().updateSettings({ list_view: "cards" });
    answers[1]?.(stale());
    await second;

    expect(useSettingsStore.getState().settings.list_view).toBe("cards");
  });

  /**
   * Given a load in flight, and the player changes a setting
   * When a second load starts, and both answer with the older value
   * Then the change stands.
   */
  it("keeps a change made before a second overlapping load starts", async () => {
    const answers = pendingLoads();

    const first = useSettingsStore.getState().loadSettings();
    await useSettingsStore.getState().updateSettings({ list_view: "cards" });
    const second = useSettingsStore.getState().loadSettings();
    answers[0](stale());
    await first;
    answers[1]?.(stale());
    await second;

    expect(useSettingsStore.getState().settings.list_view).toBe("cards");
  });

  /**
   * Given a load in flight, and a change that fails to save
   * When the load answers
   * Then the answer is used: a change that was not saved is not re-applied.
   */
  it("does not re-apply a change that failed to save", async () => {
    let answer: (value: unknown) => void = () => {};
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command === "save_settings") throw new Error("disk full");
      return new Promise((resolve) => {
        answer = resolve;
      });
    });
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});

    const loading = useSettingsStore.getState().loadSettings();
    await useSettingsStore.getState().updateSettings({ language: "fr" });
    answer({
      settings: { language: "de" },
      currency: SUPPORTED_CURRENCIES[0],
      supported_currencies: SUPPORTED_CURRENCIES,
    });
    await loading;

    expect(useSettingsStore.getState().settings.language).toBe("de");
    quiet.mockRestore();
  });
});
