import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";

export interface AppSettings {
  theme: "dark" | "light" | "system";
  language: string;
  currency: "EUR" | "GBP" | "USD";
  default_match_mode: "live" | "spectator" | "delegate";
  auto_save: boolean;
  match_speed: "slow" | "normal" | "fast";
  show_match_commentary: boolean;
  confirm_advance: boolean;
  continue_to_next_event: boolean;
  ui_scale: "small" | "normal" | "large" | "xlarge";
  high_contrast: boolean;
  /** The open sidebar's width. */
  sidebar_width: "compact" | "standard" | "wide";
  /** How the sidebar opens: as today, on hover, on a click, or never (icons only). */
  sidebar_behaviour: "normal" | "hover" | "click" | "icons";
  /** Whether the player folded the sidebar to its icon rail. */
  sidebar_collapsed: boolean;
  /** Whether a shootout starts in the automatic penalty order, without the order picker. */
  skip_shootout_picker: boolean;
  /** How every list opens: one choice for the whole game, not one per page. */
  list_view: ListView;
  /** Whether the game may connect to the internet (bug-report upload, update checks). Off by default. */
  online_features: boolean;
  /** Whether the main menu looks for an update, while online features are on. Off by default. */
  auto_update_check: boolean;
  /** Whether an update found that way installs without asking first. Off by default. */
  auto_update_install: boolean;
  /** When a player has no face image, whether the game draws a generated portrait. Off, the initials placeholder shows. */
  generate_player_portraits: boolean;
  /** The attributes the squad list shows as columns of their own. */
  squad_attribute_columns: string[];
}

export type ListView = "table" | "cards";

export interface CurrencyDefinition {
  code: AppSettings["currency"];
  symbol: string;
  exchange_rate: number;
}

export interface SettingsResponse {
  settings: Partial<AppSettings>;
  currency: CurrencyDefinition;
  supported_currencies: CurrencyDefinition[];
}

const DEFAULT_SETTINGS: AppSettings = {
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
  squad_attribute_columns: [],
};

/** Also the currency every stored amount is in, a package's included: the others are worked out from it. */
export const DEFAULT_CURRENCY: CurrencyDefinition = {
  code: "EUR",
  symbol: "€",
  exchange_rate: 1,
};

function mergeWithDefaultSettings(settings: Partial<AppSettings> = {}): AppSettings {
  return { ...DEFAULT_SETTINGS, ...settings };
}

async function persistSettings(settings: AppSettings) {
  await invoke("save_settings", { settings });
}

function indexSupportedCurrencies(
  currencies: CurrencyDefinition[] = [],
): Record<string, CurrencyDefinition> {
  const index = currencies.reduce<Record<string, CurrencyDefinition>>((acc, currency) => {
    acc[currency.code] = currency;
    return acc;
  }, {});

  if (!index[DEFAULT_CURRENCY.code]) {
    index[DEFAULT_CURRENCY.code] = DEFAULT_CURRENCY;
  }

  return index;
}

function resolveCurrency(
  code: AppSettings["currency"],
  supportedCurrencies: Record<string, CurrencyDefinition>,
): CurrencyDefinition {
  return (
    supportedCurrencies[code] ?? supportedCurrencies[DEFAULT_SETTINGS.currency] ?? DEFAULT_CURRENCY
  );
}

interface SettingsStore {
  settings: AppSettings;
  currency: CurrencyDefinition;
  supportedCurrencies: Record<string, CurrencyDefinition>;
  loaded: boolean;
  loadSettings: () => Promise<void>;
  updateSettings: (partial: Partial<AppSettings>) => Promise<void>;
}

/**
 * Only successful changes outlive a stale load response. Keeping unfinished writes separate
 * lets a failed replacement fall back to a choice already saved during the same load.
 */
let changedDuringLoad: Partial<AppSettings> | null = null;

/**
 * The load in flight, if any. Several screens ask for the settings while they are not loaded
 * (and StrictMode asks twice), so overlapping calls share one request: a second request would
 * reset what the first had recorded, and the first answer would stop the recording early.
 */
let inFlightLoad: Promise<void> | null = null;

let lastSaved = DEFAULT_SETTINGS;
let activeChanges: Partial<AppSettings> | null = null;
let pendingChanges: Partial<AppSettings> = {};
let waiting: Array<() => void> = [];

function loadedSettings(settings: Partial<AppSettings>) {
  lastSaved = mergeWithDefaultSettings({ ...settings, ...changedDuringLoad });
  return { ...lastSaved, ...activeChanges, ...pendingChanges };
}

function undoFailedChanges(changes: Partial<AppSettings>) {
  const { settings, supportedCurrencies } = useSettingsStore.getState();
  const restored = { ...settings };
  for (const key of Object.keys(changes) as (keyof AppSettings)[]) {
    if (key in pendingChanges) continue;
    Object.assign(restored, { [key]: lastSaved[key] });
  }
  useSettingsStore.setState({
    settings: restored,
    currency: resolveCurrency(restored.currency, supportedCurrencies),
  });
}

async function saveChanges() {
  while (waiting.length > 0) {
    activeChanges = pendingChanges;
    const callers = waiting;
    pendingChanges = {};
    waiting = [];

    // Each write replaces the file, so take the snapshot only after the previous save or undo.
    const settings = useSettingsStore.getState().settings;
    try {
      await persistSettings(settings);
      lastSaved = settings;
      if (changedDuringLoad) Object.assign(changedDuringLoad, activeChanges);
    } catch (err) {
      undoFailedChanges(activeChanges);
      console.error("Failed to save settings:", err);
    }
    for (const resolve of callers) resolve();
  }
  activeChanges = null;
}

export const useSettingsStore = create<SettingsStore>((set, get) => ({
  settings: mergeWithDefaultSettings(),
  currency: DEFAULT_CURRENCY,
  supportedCurrencies: indexSupportedCurrencies(),
  loaded: false,

  loadSettings: () => {
    if (inFlightLoad) return inFlightLoad;
    changedDuringLoad = {};
    const load = (async () => {
      try {
        const response = await invoke<SettingsResponse>("get_settings");
        const settings = loadedSettings(response.settings);
        const supportedCurrencies = indexSupportedCurrencies(response.supported_currencies);

        set({
          settings,
          currency: resolveCurrency(settings.currency, supportedCurrencies),
          supportedCurrencies,
          loaded: true,
        });
      } catch {
        // Nothing was read, so what the store holds stands: the defaults on a first load.
        set({ loaded: true });
      }
    })();
    // Assigned before the load can settle, and cleared from a handler attached after, so a load
    // that fails at once cannot leave a settled promise standing in for the next one.
    inFlightLoad = load;
    void load.finally(() => {
      if (inFlightLoad === load) {
        inFlightLoad = null;
        changedDuringLoad = null;
      }
    });
    return load;
  },

  updateSettings: (partial) => {
    const { settings: previous, supportedCurrencies } = get();
    const settings = { ...previous, ...partial };
    const startSave = !activeChanges && waiting.length === 0;
    if (startSave) lastSaved = previous;
    Object.assign(pendingChanges, partial);
    const saved = new Promise<void>((resolve) => waiting.push(resolve));
    set({ settings, currency: resolveCurrency(settings.currency, supportedCurrencies) });
    if (startSave) void saveChanges();
    return saved;
  },
}));
