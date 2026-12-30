import { useEffect, useState } from "react";
import { useNavigate, useLocation } from "react-router-dom";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { useSettingsStore, type AppSettings } from "../store/settingsStore";
import { useTheme } from "../context/ThemeContext";
import { SegmentedControl, Spinner, Switch, ThemeToggle, Select } from "../components/ui";
import { SUPPORTED_LANGUAGES, changeAppLanguage } from "../i18n";
import { formatAppVersion } from "../lib/appVersion";
import { Section, SettingRow } from "./Settings.components";
import { ChannelSwitchSetting } from "./Settings.channelSwitch";
import { ChannelSaveCopySetting } from "./Settings.channelSaveCopy";
import { CareersPlayedOnThereSetting } from "./Settings.channelSaveDelete";
import { ReportBugModal } from "../components/diagnostics/ReportBugModal";
import { SubmittedReports } from "../components/diagnostics/SubmittedReports";
import {
  ArrowLeft,
  Monitor,
  Moon,
  Sun,
  Gamepad2,
  Save,
  Zap,
  Trash2,
  Download,
  Globe,
  Type,
  Maximize,
  Minimize,
  Bug,
} from "lucide-react";

const CURRENCY_OPTIONS = [
  { value: "EUR", labelKey: "settings.currencyOptions.eur", symbol: "€" },
  { value: "GBP", labelKey: "settings.currencyOptions.gbp", symbol: "£" },
  { value: "USD", labelKey: "settings.currencyOptions.usd", symbol: "$" },
] as const;

const THEME_OPTION_KEYS = ["light", "dark", "system"] as const;
const MATCH_MODE_KEYS = ["live", "spectator", "delegate"] as const;
const MATCH_SPEED_KEYS = ["slow", "normal", "fast"] as const;
const UI_SCALE_KEYS = ["small", "normal", "large", "xlarge"] as const;
const SIDEBAR_WIDTH_KEYS = ["compact", "standard", "wide"] as const;
const SIDEBAR_BEHAVIOUR_KEYS = ["normal", "hover", "click", "icons"] as const;

export default function Settings() {
  const navigate = useNavigate();
  const location = useLocation();
  const { t, i18n } = useTranslation();
  const { settings, loaded, loadSettings, updateSettings } = useSettingsStore();
  const { theme, toggleTheme } = useTheme();
  const [confirmClear, setConfirmClear] = useState(false);
  const [reportingBug, setReportingBug] = useState(false);
  // Bumped whenever the report dialog closes, so a code it just received is listed straight away.
  const [reportsRefresh, setReportsRefresh] = useState(0);
  const [clearSuccess, setClearSuccess] = useState(false);
  const [exportPath, setExportPath] = useState<string | null>(null);
  const [isFullscreen, setIsFullscreen] = useState(!!document.fullscreenElement);

  // Where to go back to
  const returnTo = (location.state as { from?: string })?.from || "/";

  useEffect(() => {
    if (!loaded) loadSettings();
  }, [loaded, loadSettings]);

  // Track fullscreen state
  useEffect(() => {
    const handler = () => setIsFullscreen(!!document.fullscreenElement);
    document.addEventListener("fullscreenchange", handler);
    return () => document.removeEventListener("fullscreenchange", handler);
  }, []);

  const toggleFullscreen = async () => {
    if (document.fullscreenElement) {
      await document.exitFullscreen();
    } else {
      await document.documentElement.requestFullscreen();
    }
  };

  // Sync language with i18n when settings are loaded
  useEffect(() => {
    if (loaded && settings.language && settings.language !== i18n.language) {
      void changeAppLanguage(settings.language);
    }
  }, [loaded, settings.language, i18n]);

  const handleUpdate = (partial: Partial<AppSettings>) => {
    updateSettings(partial);

    // Sync theme with ThemeContext
    if (partial.theme) {
      const desired =
        partial.theme === "system"
          ? window.matchMedia("(prefers-color-scheme: dark)").matches
            ? "dark"
            : "light"
          : partial.theme;
      if (desired !== theme) toggleTheme();
    }

    // Sync language with i18n
    if (partial.language) {
      void changeAppLanguage(partial.language);
    }
  };

  const handleClearSaves = async () => {
    try {
      await invoke("clear_all_saves");
      setClearSuccess(true);
      setConfirmClear(false);
      setTimeout(() => setClearSuccess(false), 3000);
    } catch (err) {
      console.error("Failed to clear saves:", err);
    }
  };

  const handleExportWorld = async () => {
    try {
      // Simple export to app data dir
      const path = await invoke<string>("export_world_database", {
        exportPath: "exported_world.json",
      });
      setExportPath(path);
      setTimeout(() => setExportPath(null), 5000);
    } catch (err) {
      console.error("Failed to export world:", err);
    }
  };

  if (!loaded) {
    return (
      <div className="min-h-screen bg-gray-100 dark:bg-navy-900 flex items-center justify-center transition-colors">
        <Spinner className="w-8 h-8 border-4 border-primary-500" />
      </div>
    );
  }

  return (
    <div className="min-h-screen bg-gray-100 dark:bg-navy-900 transition-colors duration-300">
      {/* Header */}
      <header className="bg-white dark:bg-navy-800 border-b border-gray-200 dark:border-navy-700 shadow-sm">
        <div className="max-w-3xl mx-auto px-6 py-4 flex items-center justify-between">
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={() => navigate(returnTo)}
              className="p-2 rounded-lg text-gray-400 hover:text-gray-700 dark:hover:text-white hover:bg-gray-100 dark:hover:bg-navy-700 transition-colors"
            >
              <ArrowLeft className="w-5 h-5" />
            </button>
            <h1 className="text-xl font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-white">
              {t("settings.title")}
            </h1>
          </div>
          <ThemeToggle />
        </div>
      </header>

      {/* Content */}
      <div className="max-w-3xl mx-auto px-6 py-8 flex flex-col gap-8">
        {/* ─── Display ─── */}
        <Section title={t("settings.display")} icon={<Monitor className="w-5 h-5" />}>
          <SettingRow label={t("settings.theme")} description={t("settings.themeDesc")}>
            {(labelId) => (
              <SegmentedControl
                labelledBy={labelId}
                options={THEME_OPTION_KEYS.map((key) => ({
                  value: key,
                  label: t(`settings.themeOptions.${key}`),
                  icon: key === "light" ? <Sun /> : key === "dark" ? <Moon /> : <Monitor />,
                }))}
                value={settings.theme}
                onChange={(theme) => handleUpdate({ theme })}
              />
            )}
          </SettingRow>

          <SettingRow label={t("settings.language")} description={t("settings.languageDesc")}>
            <Select
              value={settings.language}
              onChange={(e) => handleUpdate({ language: e.target.value })}
              icon={<Globe className="w-4 h-4" />}
              className="min-w-48"
            >
              {SUPPORTED_LANGUAGES.map((lang) => (
                <option key={lang.code} value={lang.code}>
                  {t(lang.labelKey)}
                </option>
              ))}
            </Select>
          </SettingRow>

          <SettingRow label={t("settings.currency")} description={t("settings.currencyDesc")}>
            <Select
              value={settings.currency}
              onChange={(e) =>
                handleUpdate({
                  currency: e.target.value as AppSettings["currency"],
                })
              }
              className="min-w-48"
            >
              {CURRENCY_OPTIONS.map((c) => (
                <option key={c.value} value={c.value}>
                  {c.symbol} {t(c.labelKey)}
                </option>
              ))}
            </Select>
          </SettingRow>

          <SettingRow label={t("settings.uiScale")} description={t("settings.uiScaleDesc")}>
            {(labelId) => (
              <div className="flex max-w-full items-center gap-2">
                <Type aria-hidden="true" className="w-4 h-4 shrink-0 text-fg-subtle" />
                <SegmentedControl
                  labelledBy={labelId}
                  options={UI_SCALE_KEYS.map((key) => ({
                    value: key,
                    label: t(`settings.uiScaleOptions.${key}`),
                  }))}
                  value={settings.ui_scale}
                  onChange={(ui_scale) => handleUpdate({ ui_scale })}
                />
              </div>
            )}
          </SettingRow>

          <SettingRow
            label={t("settings.sidebarWidth")}
            description={t("settings.sidebarWidthDesc")}
          >
            {(labelId) => (
              <SegmentedControl
                labelledBy={labelId}
                options={SIDEBAR_WIDTH_KEYS.map((key) => ({
                  value: key,
                  label: t(`settings.sidebarWidthOptions.${key}`),
                }))}
                value={settings.sidebar_width}
                onChange={(sidebar_width) => handleUpdate({ sidebar_width })}
              />
            )}
          </SettingRow>

          <SettingRow
            label={t("settings.sidebarBehaviour")}
            description={t("settings.sidebarBehaviourDesc")}
          >
            {(labelId) => (
              <SegmentedControl
                labelledBy={labelId}
                options={SIDEBAR_BEHAVIOUR_KEYS.map((key) => ({
                  value: key,
                  label: t(`settings.sidebarBehaviourOptions.${key}`),
                }))}
                value={settings.sidebar_behaviour}
                onChange={(sidebar_behaviour) => handleUpdate({ sidebar_behaviour })}
              />
            )}
          </SettingRow>

          <SettingRow
            label={t("settings.highContrast")}
            description={t("settings.highContrastDesc")}
          >
            {(labelId) => (
              <Switch
                labelledBy={labelId}
                checked={settings.high_contrast}
                onChange={(high_contrast) => handleUpdate({ high_contrast })}
              />
            )}
          </SettingRow>

          <SettingRow
            label={t("settings.playerPortraits")}
            description={t("settings.playerPortraitsDesc")}
          >
            {(labelId) => (
              <Switch
                labelledBy={labelId}
                checked={settings.generate_player_portraits}
                onChange={(generate_player_portraits) =>
                  handleUpdate({ generate_player_portraits })
                }
              />
            )}
          </SettingRow>

          <SettingRow label={t("settings.fullscreen")} description={t("settings.fullscreenDesc")}>
            <button
              type="button"
              onClick={toggleFullscreen}
              className="flex items-center gap-2 px-4 py-2 rounded-lg bg-gray-100 dark:bg-navy-700 text-gray-700 dark:text-gray-300 hover:bg-gray-200 dark:hover:bg-navy-600 text-sm font-heading font-bold uppercase tracking-wider transition-colors"
            >
              {isFullscreen ? <Minimize className="w-4 h-4" /> : <Maximize className="w-4 h-4" />}
              {isFullscreen ? t("settings.exitFullscreen") : t("settings.enterFullscreen")}
            </button>
          </SettingRow>
        </Section>

        {/* ─── Gameplay ─── */}
        <Section title={t("settings.gameplay")} icon={<Gamepad2 className="w-5 h-5" />}>
          <SettingRow
            label={t("settings.defaultMatchMode")}
            description={t("settings.defaultMatchModeDesc")}
          >
            <Select
              value={settings.default_match_mode}
              onChange={(e) =>
                handleUpdate({
                  default_match_mode: e.target.value as AppSettings["default_match_mode"],
                })
              }
              className="min-w-48"
            >
              {MATCH_MODE_KEYS.map((k) => (
                <option key={k} value={k}>
                  {t(`settings.matchModes.${k}`)}
                </option>
              ))}
            </Select>
          </SettingRow>

          <SettingRow label={t("settings.matchSpeed")} description={t("settings.matchSpeedDesc")}>
            {(labelId) => (
              <SegmentedControl
                labelledBy={labelId}
                options={MATCH_SPEED_KEYS.map((k) => ({
                  value: k,
                  label: t(`settings.speeds.${k}`),
                }))}
                value={settings.match_speed}
                onChange={(match_speed) => handleUpdate({ match_speed })}
              />
            )}
          </SettingRow>

          <SettingRow
            label={t("settings.matchCommentary")}
            description={t("settings.matchCommentaryDesc")}
          >
            {(labelId) => (
              <Switch
                labelledBy={labelId}
                checked={settings.show_match_commentary}
                onChange={(show_match_commentary) => handleUpdate({ show_match_commentary })}
              />
            )}
          </SettingRow>

          <SettingRow
            label={t("settings.confirmAdvance")}
            description={t("settings.confirmAdvanceDesc")}
          >
            {(labelId) => (
              <Switch
                labelledBy={labelId}
                checked={settings.confirm_advance}
                onChange={(confirm_advance) => handleUpdate({ confirm_advance })}
              />
            )}
          </SettingRow>

          <SettingRow
            label={t("settings.continueToNextEvent")}
            description={t("settings.continueToNextEventDesc")}
          >
            {(labelId) => (
              <Switch
                labelledBy={labelId}
                checked={settings.continue_to_next_event}
                onChange={(continue_to_next_event) => handleUpdate({ continue_to_next_event })}
              />
            )}
          </SettingRow>

          <SettingRow
            label={t("settings.skipShootoutPicker")}
            description={t("settings.skipShootoutPickerDesc")}
          >
            {(labelId) => (
              <Switch
                labelledBy={labelId}
                checked={settings.skip_shootout_picker}
                onChange={(skip_shootout_picker) => handleUpdate({ skip_shootout_picker })}
              />
            )}
          </SettingRow>
        </Section>

        {/* ─── Saves & Data ─── */}
        <Section title={t("settings.savesData")} icon={<Save className="w-5 h-5" />}>
          <SettingRow label={t("settings.autoSave")} description={t("settings.autoSaveDesc")}>
            {(labelId) => (
              <Switch
                labelledBy={labelId}
                checked={settings.auto_save}
                onChange={(auto_save) => handleUpdate({ auto_save })}
              />
            )}
          </SettingRow>

          <SettingRow label={t("settings.exportWorld")} description={t("settings.exportWorldDesc")}>
            <button
              type="button"
              onClick={handleExportWorld}
              className="flex items-center gap-2 px-4 py-2 rounded-lg bg-primary-500/10 text-primary-600 dark:text-primary-400 hover:bg-primary-500/20 text-sm font-heading font-bold uppercase tracking-wider transition-colors"
            >
              <Download className="w-4 h-4" />
              {t("settings.export")}
            </button>
          </SettingRow>
          {exportPath && (
            <p className="text-xs text-primary-500 -mt-2 ml-1">
              {t("settings.exportedTo", { path: exportPath })}
            </p>
          )}

          <ChannelSaveCopySetting />
          <CareersPlayedOnThereSetting />

          <div className="border-t border-gray-200 dark:border-navy-600 pt-4 mt-2">
            <SettingRow
              label={t("settings.clearSaves")}
              description={t("settings.clearSavesDesc")}
              danger
            >
              {confirmClear ? (
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={handleClearSaves}
                    className="px-4 py-2 rounded-lg bg-red-500 text-white text-sm font-heading font-bold uppercase tracking-wider hover:bg-red-600 transition-colors"
                  >
                    {t("common.confirm")}
                  </button>
                  <button
                    type="button"
                    onClick={() => setConfirmClear(false)}
                    className="px-4 py-2 rounded-lg bg-gray-200 dark:bg-navy-600 text-gray-700 dark:text-gray-300 text-sm font-heading font-bold uppercase tracking-wider hover:bg-gray-300 dark:hover:bg-navy-500 transition-colors"
                  >
                    {t("common.cancel")}
                  </button>
                </div>
              ) : clearSuccess ? (
                <span className="text-sm text-primary-500 font-heading font-bold uppercase tracking-wider">
                  {t("settings.savesCleared")}
                </span>
              ) : (
                <button
                  type="button"
                  onClick={() => setConfirmClear(true)}
                  className="flex items-center gap-2 px-4 py-2 rounded-lg bg-red-500/10 text-red-500 hover:bg-red-500/20 text-sm font-heading font-bold uppercase tracking-wider transition-colors"
                >
                  <Trash2 className="w-4 h-4" />
                  {t("settings.clear")}
                </button>
              )}
            </SettingRow>
          </div>
        </Section>

        {/* ─── Help ─── */}
        <Section title={t("settings.help")} icon={<Bug className="w-5 h-5" />}>
          <SettingRow
            label={t("settings.onlineFeatures")}
            description={t("settings.onlineFeaturesDesc")}
          >
            {(labelId) => (
              <Switch
                labelledBy={labelId}
                checked={settings.online_features}
                onChange={(online_features) => handleUpdate({ online_features })}
              />
            )}
          </SettingRow>
          <SettingRow
            label={t("settings.autoUpdateCheck")}
            description={t("settings.autoUpdateCheckDesc")}
          >
            {(labelId, descriptionId) => (
              <Switch
                labelledBy={labelId}
                describedBy={descriptionId}
                // Shown off while it cannot act; the saved choice returns with online features.
                checked={settings.online_features && settings.auto_update_check}
                disabled={!settings.online_features}
                onChange={(auto_update_check) => handleUpdate({ auto_update_check })}
              />
            )}
          </SettingRow>
          <SettingRow
            label={t("settings.autoUpdateInstall")}
            description={t("settings.autoUpdateInstallDesc")}
          >
            {(labelId, descriptionId) => (
              <Switch
                labelledBy={labelId}
                describedBy={descriptionId}
                checked={
                  settings.online_features &&
                  settings.auto_update_check &&
                  settings.auto_update_install
                }
                disabled={!settings.online_features || !settings.auto_update_check}
                onChange={(auto_update_install) => handleUpdate({ auto_update_install })}
              />
            )}
          </SettingRow>
          <ChannelSwitchSetting />
          <SettingRow label={t("settings.reportBug")} description={t("settings.reportBugDesc")}>
            <button
              type="button"
              onClick={() => setReportingBug(true)}
              className="flex items-center gap-2 px-4 py-2 rounded-lg bg-primary-500/10 text-primary-600 dark:text-primary-400 hover:bg-primary-500/20 text-sm font-heading font-bold uppercase tracking-wider transition-colors focus:outline-none focus:ring-2 focus:ring-primary-500 focus:ring-offset-2 dark:focus:ring-offset-navy-800"
            >
              <Bug className="w-4 h-4" />
              {t("settings.report")}
            </button>
          </SettingRow>
          <SubmittedReports refreshKey={reportsRefresh} />
        </Section>

        {/* ─── About ─── */}
        <Section title={t("settings.about")} icon={<Zap className="w-5 h-5" />}>
          <div className="flex justify-between items-center">
            <div>
              <p className="text-sm font-medium text-gray-800 dark:text-gray-200">
                {t("app.name")}
              </p>
              <p className="text-xs text-gray-500 dark:text-gray-400 mt-0.5">
                {formatAppVersion()}
              </p>
            </div>
            <span className="text-[10px] font-heading uppercase tracking-widest text-gray-400 dark:text-gray-600">
              {t("app.publisher")}
            </span>
          </div>
        </Section>
      </div>

      {reportingBug && (
        <ReportBugModal
          onClose={() => {
            setReportingBug(false);
            setReportsRefresh((count) => count + 1);
          }}
          onUploaded={() => setReportsRefresh((count) => count + 1)}
        />
      )}
    </div>
  );
}
