import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ThemeProvider } from "../context/ThemeContext";
import { useSettingsStore } from "../store/settingsStore";
import Settings from "./Settings";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, isTauri: () => false }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

// The theme provider asks the system for its colour scheme; jsdom has no matchMedia.
Object.defineProperty(window, "matchMedia", {
  writable: true,
  value: vi.fn().mockImplementation((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })),
});

function renderSettings() {
  render(
    <MemoryRouter>
      <ThemeProvider>
        <Settings />
      </ThemeProvider>
    </MemoryRouter>,
  );
}

const savedSettings = () =>
  invokeMock.mock.calls
    .filter(([command]) => command === "save_settings")
    .map(([, args]) => (args as { settings: Record<string, unknown> }).settings);

const lastSaved = () => {
  const saved = savedSettings();
  return saved[saved.length - 1];
};

// The store as a fresh launch has it: a choice saved by one test must not be the next one's.
const freshStore = useSettingsStore.getState();

/** The backend answers with these saved settings; the rest are the store's defaults. */
function answerWithSaved(settings: Record<string, unknown>) {
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "get_settings") {
      return {
        settings,
        currency: { code: "EUR", symbol: "€", exchange_rate: 1 },
        supported_currencies: [{ code: "EUR", symbol: "€", exchange_rate: 1 }],
      };
    }
    return command.startsWith("list_") ? [] : null;
  });
}

beforeEach(() => {
  useSettingsStore.setState(freshStore, true);
  invokeMock.mockReset();
  answerWithSaved({});
});

describe("Settings: the sidebar", () => {
  /**
   * Given the Display settings
   * When the player picks the Compact width, then Expand on click
   * Then each is saved, so the sidebar opens that way from now on.
   */
  it("saves the sidebar's width and behaviour", async () => {
    renderSettings();

    const width = await screen.findByRole("radiogroup", { name: "settings.sidebarWidth" });
    fireEvent.click(
      within(width).getByRole("radio", { name: "settings.sidebarWidthOptions.compact" }),
    );
    await waitFor(() => expect(lastSaved()).toMatchObject({ sidebar_width: "compact" }));

    const behaviour = screen.getByRole("radiogroup", { name: "settings.sidebarBehaviour" });
    fireEvent.click(
      within(behaviour).getByRole("radio", { name: "settings.sidebarBehaviourOptions.click" }),
    );
    await waitFor(() =>
      expect(lastSaved()).toMatchObject({
        sidebar_width: "compact",
        sidebar_behaviour: "click",
      }),
    );
  });

  /** Given the Display settings, then both rows offer every choice, named for the player. */
  it("offers every width and behaviour", async () => {
    renderSettings();
    const width = await screen.findByRole("radiogroup", { name: "settings.sidebarWidth" });
    for (const option of ["compact", "standard", "wide"]) {
      expect(
        within(width).getByRole("radio", { name: `settings.sidebarWidthOptions.${option}` }),
      ).toBeInTheDocument();
    }
    const behaviour = screen.getByRole("radiogroup", { name: "settings.sidebarBehaviour" });
    for (const option of ["normal", "hover", "click", "icons"]) {
      expect(
        within(behaviour).getByRole("radio", {
          name: `settings.sidebarBehaviourOptions.${option}`,
        }),
      ).toBeInTheDocument();
    }
  });
});

describe("Settings: the choices", () => {
  /**
   * Given the Settings page
   * When a screen reader reaches each row with a choice of a few
   * Then it is a radio group named by the row's own label, with the saved choice checked and the
   * only one in the tab order: theme, UI scale, sidebar width, sidebar behaviour, match speed.
   */
  it.each([
    ["settings.theme", "settings.themeOptions.dark"],
    ["settings.uiScale", "settings.uiScaleOptions.normal"],
    ["settings.sidebarWidth", "settings.sidebarWidthOptions.standard"],
    ["settings.sidebarBehaviour", "settings.sidebarBehaviourOptions.normal"],
    ["settings.matchSpeed", "settings.speeds.normal"],
  ])("draws %s as a radio group named by its row", async (row, saved) => {
    renderSettings();
    const group = await screen.findByRole("radiogroup", { name: row });
    const checked = within(group).getByRole("radio", { checked: true });
    expect(checked).toHaveAccessibleName(saved);
    expect(checked).toHaveAttribute("tabindex", "0");
    for (const other of within(group).getAllByRole("radio", { checked: false })) {
      expect(other).toHaveAttribute("tabindex", "-1");
    }
  });

  /**
   * Given the sidebar behaviour on Normal, with the focus on it
   * When the player presses the right arrow
   * Then the choice and the focus move to Expand on hover, and it is saved.
   */
  it("moves a choice with the arrow keys", async () => {
    renderSettings();
    const behaviour = await screen.findByRole("radiogroup", { name: "settings.sidebarBehaviour" });
    const normal = within(behaviour).getByRole("radio", {
      name: "settings.sidebarBehaviourOptions.normal",
    });
    normal.focus();
    fireEvent.keyDown(normal, { key: "ArrowRight" });
    await waitFor(() => expect(lastSaved()).toMatchObject({ sidebar_behaviour: "hover" }));
    expect(
      within(behaviour).getByRole("radio", { name: "settings.sidebarBehaviourOptions.hover" }),
    ).toHaveFocus();
  });

  /**
   * Given each on/off setting saved as the opposite of its default
   * When a screen reader reaches it on the Settings page
   * Then it is a switch named by its row's label, saying the saved state (not the default);
   * flipping it saves the other state.
   */
  it.each([
    ["settings.highContrast", "high_contrast", false],
    ["settings.matchCommentary", "show_match_commentary", true],
    ["settings.confirmAdvance", "confirm_advance", false],
    ["settings.continueToNextEvent", "continue_to_next_event", false],
    ["settings.skipShootoutPicker", "skip_shootout_picker", false],
    ["settings.autoSave", "auto_save", true],
    ["settings.playerPortraits", "generate_player_portraits", true],
  ] as const)("draws %s as a switch named by its row", async (row, field, byDefault) => {
    const saved = !byDefault;
    answerWithSaved({ [field]: saved });
    renderSettings();
    const control = await screen.findByRole("switch", { name: row });
    await waitFor(() => expect(control).toHaveAttribute("aria-checked", String(saved)));

    fireEvent.click(control);
    await waitFor(() => expect(lastSaved()).toMatchObject({ [field]: byDefault }));
  });
});

describe("Settings: online features", () => {
  /**
   * Given a player who never chose (online features are off for everyone by default)
   * When they turn online features on in Settings
   * Then the setting is saved on, and the switch says so.
   */
  it("starts off and saves online features on when the player turns them on", async () => {
    renderSettings();

    const toggle = await screen.findByRole("switch", { name: "settings.onlineFeatures" });
    expect(toggle).not.toBeChecked();
    fireEvent.click(toggle);

    await waitFor(() => expect(lastSaved()?.online_features).toBe(true));
    expect(toggle).toBeChecked();
  });
});

describe("Settings: updates", () => {
  /**
   * Given a stable build, whose backend says a switch goes to the nightly
   * When Settings opens
   * Then the page offers to try the nightly.
   */
  it("offers the channel switch", async () => {
    const settings = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (command: string, args?: unknown) =>
      command === "channel_switch_plan"
        ? {
            target: "nightly",
            route: "installer",
            download_page: "https://github.com/openfootmanager/openfootmanager/releases",
          }
        : settings?.(command, args),
    );
    renderSettings();

    expect(
      await screen.findByRole("button", { name: "channelSwitch.toNightlyAction" }),
    ).toBeVisible();
  });

  /**
   * Given a player who never chose
   * When they turn online features on
   * Then the update check stays off: turning online features on never starts checks (25 Nov ruling).
   */
  it("leaves the update check off when the player turns online features on", async () => {
    renderSettings();

    fireEvent.click(await screen.findByRole("switch", { name: "settings.onlineFeatures" }));
    await waitFor(() => expect(lastSaved()?.online_features).toBe(true));

    expect(lastSaved()?.auto_update_check).toBe(false);
    expect(lastSaved()?.auto_update_install).toBe(false);
    expect(screen.getByRole("switch", { name: "settings.autoUpdateCheck" })).not.toBeChecked();
  });

  /**
   * Given the two update switches
   * When a screen reader reaches them
   * Then each reads its description, which says what it depends on.
   */
  it("describes each update switch by what it needs", async () => {
    renderSettings();

    expect(
      await screen.findByRole("switch", { name: "settings.autoUpdateCheck" }),
    ).toHaveAccessibleDescription("settings.autoUpdateCheckDesc");
    expect(
      screen.getByRole("switch", { name: "settings.autoUpdateInstall" }),
    ).toHaveAccessibleDescription("settings.autoUpdateInstallDesc");
  });

  /**
   * Given both update switches saved on, and then online features turned off
   * When the player looks at them
   * Then both show off, because neither can act; the saved choice comes back with online features.
   */
  it("shows the update switches off while online features are off", async () => {
    answerWithSaved({ online_features: false, auto_update_check: true, auto_update_install: true });
    renderSettings();

    const check = await screen.findByRole("switch", { name: "settings.autoUpdateCheck" });
    await waitFor(() => expect(check).toBeDisabled());
    expect(check).not.toBeChecked();
    expect(screen.getByRole("switch", { name: "settings.autoUpdateInstall" })).not.toBeChecked();
  });

  /**
   * Given online features on, and auto-install saved on but the check off
   * When the player looks at auto-install
   * Then it shows off: it cannot act without the check.
   */
  it("shows auto-install off while the check is off", async () => {
    answerWithSaved({ online_features: true, auto_update_check: false, auto_update_install: true });
    renderSettings();

    const check = await screen.findByRole("switch", { name: "settings.autoUpdateCheck" });
    await waitFor(() => expect(check).toBeEnabled());
    expect(screen.getByRole("switch", { name: "settings.autoUpdateInstall" })).not.toBeChecked();
  });

  /**
   * Given online features off (how every install starts)
   * When the player opens Settings
   * Then both update switches are off and cannot be turned on: nothing goes online without the
   * master switch.
   */
  it("keeps both update switches off and unavailable while online features are off", async () => {
    renderSettings();

    const check = await screen.findByRole("switch", { name: "settings.autoUpdateCheck" });
    const install = screen.getByRole("switch", { name: "settings.autoUpdateInstall" });
    expect(check).not.toBeChecked();
    expect(check).toBeDisabled();
    expect(install).not.toBeChecked();
    expect(install).toBeDisabled();
  });

  /**
   * Given online features just turned on
   * When the player looks at the update switches
   * Then both are still off (they start off, 25 Nov ruling); the check can now be turned on, and
   * auto-install only once the check is on.
   */
  it("starts both update switches off when online features are turned on", async () => {
    answerWithSaved({ online_features: true });
    renderSettings();

    const check = await screen.findByRole("switch", { name: "settings.autoUpdateCheck" });
    const install = screen.getByRole("switch", { name: "settings.autoUpdateInstall" });
    await waitFor(() => expect(check).toBeEnabled());
    expect(check).not.toBeChecked();
    expect(install).not.toBeChecked();
    expect(install).toBeDisabled();
  });

  /**
   * Given online features on
   * When the player turns on the check, then auto-install
   * Then each is saved on in turn.
   */
  it("saves the check, then auto-install, as the player turns them on", async () => {
    answerWithSaved({ online_features: true });
    renderSettings();

    const check = await screen.findByRole("switch", { name: "settings.autoUpdateCheck" });
    await waitFor(() => expect(check).toBeEnabled());
    fireEvent.click(check);
    await waitFor(() => expect(lastSaved()?.auto_update_check).toBe(true));
    expect(lastSaved()?.auto_update_install).toBe(false);

    const install = screen.getByRole("switch", { name: "settings.autoUpdateInstall" });
    await waitFor(() => expect(install).toBeEnabled());
    fireEvent.click(install);
    await waitFor(() => expect(lastSaved()?.auto_update_install).toBe(true));
  });
});

describe("Settings: copying careers from the stable build", () => {
  const PLAN = {
    copyable: [
      {
        db_filename: "treble.db",
        name: "Treble Season",
        manager_name: "Ada Lovelace",
        team_name: "London FC",
        last_played_at: "2026-11-01T10:00:00Z",
      },
    ],
    newer: [],
    played_since: [],
    unreadable: [],
  };

  const beforeClear = { ...PLAN, copyable: [], played_since: PLAN.copyable };
  const shared = {
    save_id: "treble",
    name: "Treble Season",
    manager_name: "Ada Lovelace",
    team_name: "London FC",
    last_played_here: "2026-10-01T10:00:00Z",
    last_played_there: "2026-11-01T10:00:00Z",
  };
  const cleared = { kept: null, failed_names: [], unread_count: 0, index_update_failed: false };

  function confirmClear() {
    fireEvent.click(screen.getByRole("button", { name: "settings.clear" }));
    fireEvent.click(screen.getByRole("button", { name: "common.confirm" }));
  }

  /** Given a shared career, when clearing finishes, then both rows show the new lists without reopening Settings. */
  it.each(["success", "partial", "index error", "rejection"])(
    "refreshes both career lists after a clear ends in %s",
    async (result) => {
      const settings = invokeMock.getMockImplementation();
      let deleted = false;
      invokeMock.mockImplementation(async (command: string, args?: unknown) => {
        if (command === "careers_played_on_there") {
          return { there: "stable", careers: deleted ? [] : [shared] };
        }
        if (command === "channel_save_copy_plan") {
          return { from: "stable", plan: deleted ? PLAN : beforeClear };
        }
        if (command === "clear_all_saves") {
          deleted = true;
          if (result === "rejection") throw "be.error.saveIndex.writeFailed";
          return {
            ...cleared,
            failed_names: result === "partial" ? ["Cup"] : [],
            index_update_failed: result === "index error",
          };
        }
        return settings?.(command, args);
      });
      renderSettings();
      expect(
        await screen.findByRole("button", { name: "channelSaveDelete.deleteLabel" }),
      ).toBeVisible();
      expect(screen.getByRole("button", { name: "stableSaveCopy.settingAction" })).toBeVisible();

      confirmClear();

      await waitFor(() => {
        for (const command of ["channel_save_copy_plan", "careers_played_on_there"]) {
          expect(invokeMock.mock.calls.filter(([name]) => name === command)).toHaveLength(2);
        }
      });
      expect(screen.queryByRole("button", { name: "channelSaveDelete.deleteLabel" })).toBeNull();
      expect(screen.queryByText(shared.name)).toBeNull();
      fireEvent.click(await screen.findByRole("button", { name: "stableSaveCopy.settingAction" }));
      const dialog = screen.getByRole("dialog", { name: "stableSaveCopy.settingsTitle" });
      expect(
        within(dialog).getByRole("list", { name: "stableSaveCopy.copyableHeading" }),
      ).toHaveTextContent(shared.name);
      expect(
        within(dialog).queryByRole("list", { name: "stableSaveCopy.playedSinceHeading" }),
      ).toBeNull();
      expect(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" })).toBeEnabled();
    },
  );

  /** Given a slow clear, when it is pending, then neither old offer can be acted on. */
  it("takes both offers off screen until clearing finishes", async () => {
    const settings = invokeMock.getMockImplementation();
    let finish!: () => void;
    const pending = new Promise<void>((resolve) => {
      finish = resolve;
    });
    invokeMock.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "careers_played_on_there") return { there: "stable", careers: [shared] };
      if (command === "channel_save_copy_plan") return { from: "stable", plan: beforeClear };
      if (command === "clear_all_saves") {
        await pending;
        return { ...cleared, failed_names: [shared.name] };
      }
      return settings?.(command, args);
    });
    renderSettings();
    expect(await screen.findByText(shared.name)).toBeVisible();
    expect(screen.getByRole("button", { name: "stableSaveCopy.settingAction" })).toBeVisible();

    confirmClear();

    expect(screen.queryByRole("button", { name: "channelSaveDelete.deleteLabel" })).toBeNull();
    expect(screen.queryByRole("button", { name: "stableSaveCopy.settingAction" })).toBeNull();
    await act(async () => finish());
    expect(await screen.findByText(shared.name)).toBeVisible();
    expect(screen.getByRole("button", { name: "settings.clear" })).toHaveFocus();
  });

  /** Given two clears and a slow read after the first, when it replies last, then the second result wins. */
  it("ignores a late list from an earlier clear", async () => {
    const settings = invokeMock.getMockImplementation();
    let clears = 0;
    let finish!: () => void;
    const pending = new Promise<void>((resolve) => {
      finish = resolve;
    });
    invokeMock.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "clear_all_saves") {
        clears++;
        return clears === 1 ? { ...cleared, failed_names: [shared.name] } : cleared;
      }
      if (command === "careers_played_on_there") {
        const careers = clears < 2 ? [shared] : [];
        if (clears === 1) await pending;
        return { there: "stable", careers };
      }
      return settings?.(command, args);
    });
    renderSettings();
    expect(await screen.findByText(shared.name)).toBeVisible();
    confirmClear();
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.filter(([name]) => name === "careers_played_on_there"),
      ).toHaveLength(2),
    );
    confirmClear();
    expect(await screen.findByText("settings.savesCleared")).toBeVisible();

    await act(async () => finish());

    expect(screen.queryByText(shared.name)).toBeNull();
    expect(
      invokeMock.mock.calls.filter(([name]) => name === "careers_played_on_there"),
    ).toHaveLength(3);
  });

  /** The nightly: the backend has a plan for Settings, and copies when asked. */
  function answerAsNightly() {
    const settings = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "channel_save_copy_plan") return { from: "stable", plan: PLAN };
      if (command === "copy_other_channel_saves") {
        return {
          copied: PLAN.copyable,
          copied_as_new: [],
          already_present: [],
          newer: [],
          failed: [],
        };
      }
      return settings?.(command, args);
    });
  }

  /**
   * Given the nightly build, whose player may have declined the first-launch offer,
   * When Settings opens and the player reviews the stable careers and copies them
   * Then the copy runs from Settings and its outcome is shown.
   */
  it("offers the copy from Settings on the nightly", async () => {
    answerAsNightly();
    renderSettings();

    fireEvent.click(await screen.findByRole("button", { name: "stableSaveCopy.settingAction" }));
    const dialog = await screen.findByRole("dialog", { name: "stableSaveCopy.settingsTitle" });
    expect(dialog).toHaveTextContent("Treble Season");
    fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));

    expect(await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" })).toBeVisible();
    expect(invokeMock).toHaveBeenCalledWith("copy_other_channel_saves");
  });

  /**
   * Given the stable build, and a nightly that has saves of its own
   * When Settings opens and the player reviews the copy
   * Then the entry and its dialog name the nightly build as where the careers come from.
   */
  it("offers the nightly's careers from Settings on the stable build", async () => {
    const settings = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "channel_save_copy_plan") return { from: "nightly", plan: PLAN };
      return settings?.(command, args);
    });
    renderSettings();

    expect(await screen.findByText("nightlySaveCopy.settingLabel")).toBeVisible();
    expect(screen.queryByText("stableSaveCopy.settingLabel")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "stableSaveCopy.settingAction" }));
    expect(
      await screen.findByRole("dialog", { name: "nightlySaveCopy.settingsTitle" }),
    ).toHaveTextContent("nightlySaveCopy.settingsBody");
  });

  /**
   * Given a build whose backend has no plan for Settings: the stable build before any nightly
   * has run on this machine
   * When Settings opens
   * Then there is no entry to copy careers.
   */
  it("has no copy entry when there is no other build to copy from", async () => {
    renderSettings();

    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("channel_save_copy_plan"));
    expect(screen.queryByText("stableSaveCopy.settingLabel")).toBeNull();
    expect(screen.queryByText("nightlySaveCopy.settingLabel")).toBeNull();
  });
});

describe("Settings: loading", () => {
  /** Given the settings have not loaded, when the page renders, then it says it is loading. */
  it("announces that the settings are loading", () => {
    renderSettings();

    expect(screen.getByRole("status")).toHaveTextContent("common.loading");
  });
});
