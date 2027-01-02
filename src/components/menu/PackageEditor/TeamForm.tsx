import { choiceContrast } from "../../ui/contrast";
import { KIT_PATTERNS, TEAM_COLOR, WIRE_MAX } from "../../../store/generated/PackageRules";
import { useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { useIdSuggestion } from "./useIdSuggestion";
import { ArrowLeft, CheckCircle, ImagePlus, X } from "lucide-react";
import { LabeledInput, LabeledSelect, labelClass } from "./primitives";
import { useAssetPicker } from "./useAssetPicker";
import { CountryCombobox } from "../../ui/CountryCombobox";
import { Spinner } from "../../ui/Spinner";
import JerseyIcon from "../../ui/JerseyIcon";
import { PLAY_STYLES, choicesIncludingWritten, makeRange, parseRangeBound } from "./helpers";
import {
  REPUTATION_MAX,
  deriveTransferBudget,
  formatCompactAmount,
  reputationBandKey,
} from "./teamRanges.helpers";
import type { KitPattern, TeamDef } from "./types";
import { TeamPreviewCard } from "./TeamPreviewCard";

interface TeamFormProps {
  editingTeam: TeamDef;
  editingTeamIndex: number | null;
  isBusy: boolean;
  projectDir?: string;
  onBack: () => void;
  onSave: () => void;
  updateField: <K extends keyof TeamDef>(key: K, value: TeamDef[K]) => void;
  /**
   * Writes through to the saved record instead of only the form buffer. The
   * logo pick already copied the image into the package, so the path must not
   * depend on the user remembering to press Save.
   */
  commitField?: <K extends keyof TeamDef>(key: K, value: TeamDef[K]) => void;
  onAssetError: (err: unknown) => void;
}

export function TeamForm({
  editingTeam,
  editingTeamIndex,
  isBusy,
  projectDir,
  onBack,
  onSave,
  updateField,
  commitField,
  onAssetError,
}: TeamFormProps) {
  const { t, i18n } = useTranslation();
  const colorId = useId();
  const writtenPattern = editingTeam.kitPattern ?? "Solid";
  const suggestion = useIdSuggestion(editingTeamIndex === null, editingTeam, (id) =>
    updateField("id", id),
  );
  const {
    dataUrl: logoDataUrl,
    pick: pickLogo,
    clear: clearLogo,
  } = useAssetPicker({
    relPath: editingTeam.logo,
    projectDir,
    entityKind: "team",
    entityId: () => editingTeam.id || `unnamed-team-${Date.now()}`,
    commit: (relPath) => (commitField ?? updateField)("logo", relPath),
    onError: onAssetError,
  });

  // Both range fields are bare numbers with no natural units. Reputation runs
  // 0–1000 rather than the 0–100 an author reasonably assumes, and finance
  // silently sets the club's transfer budget — so say what the values mean.
  const reputationRange = editingTeam.reputationRange;
  const reputationReadout = (() => {
    if (!reputationRange) return null;
    const [min, max] = reputationRange;
    const minBand = t(`worldEditor.repBands.${reputationBandKey(min)}`);
    const maxBand = t(`worldEditor.repBands.${reputationBandKey(max)}`);
    return minBand === maxBand
      ? t("worldEditor.repReadoutSingle", { min, max, scaleMax: REPUTATION_MAX, band: minBand })
      : t("worldEditor.repReadoutSpan", { min, max, scaleMax: REPUTATION_MAX, minBand, maxBand });
  })();

  const financeRange = editingTeam.financeRange;
  const budgetReadout = financeRange
    ? t("worldEditor.budgetReadout", {
        min: formatCompactAmount(financeRange[0], i18n.language),
        max: formatCompactAmount(financeRange[1], i18n.language),
        transferMin: formatCompactAmount(deriveTransferBudget(financeRange[0]), i18n.language),
        transferMax: formatCompactAmount(deriveTransferBudget(financeRange[1]), i18n.language),
      })
    : null;

  const [repMin, setRepMin] = useState<string>(editingTeam.reputationRange?.[0]?.toString() ?? "");
  const [repMax, setRepMax] = useState<string>(editingTeam.reputationRange?.[1]?.toString() ?? "");
  const [finMin, setFinMin] = useState<string>(editingTeam.financeRange?.[0]?.toString() ?? "");
  const [finMax, setFinMax] = useState<string>(editingTeam.financeRange?.[1]?.toString() ?? "");

  useEffect(() => {
    setRepMin(editingTeam.reputationRange?.[0]?.toString() ?? "");
    setRepMax(editingTeam.reputationRange?.[1]?.toString() ?? "");
    setFinMin(editingTeam.financeRange?.[0]?.toString() ?? "");
    setFinMax(editingTeam.financeRange?.[1]?.toString() ?? "");
    // Sync only when the selected entity changes, not on every field edit
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editingTeamIndex]);

  return (
    <div className="flex gap-6 items-start">
      <div className="flex-1 min-w-0 flex flex-col gap-4">
        <div className="flex items-center gap-2 mb-2">
          <button
            type="button"
            onClick={onBack}
            className="text-gray-400 hover:text-gray-700 dark:hover:text-white transition-colors p-1 rounded-lg hover:bg-gray-100 dark:hover:bg-navy-600"
          >
            <ArrowLeft className="w-5 h-5" />
          </button>
          <h2 className="text-xl font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-white">
            {editingTeamIndex === null ? t("worldEditor.addTeam") : t("worldEditor.editTeam")}
          </h2>
        </div>

        <div className="flex flex-col gap-3">
          <LabeledInput
            label={t("worldEditor.teamId")}
            value={editingTeam.id}
            onChange={suggestion.edit}
            placeholder="man-utd"
            help={t("worldEditor.help.teamId")}
          />
          {suggestion.error}
          <LabeledInput
            label={t("worldEditor.teamName")}
            value={editingTeam.name}
            onChange={(v) => updateField("name", v)}
          />
          <LabeledInput
            label={t("worldEditor.teamShortName")}
            value={editingTeam.shortName}
            onChange={(v) => updateField("shortName", v)}
          />

          {projectDir && (
            <div className="flex flex-col gap-1">
              <label className={labelClass}>{t("worldEditor.teamLogo")}</label>
              <div className="flex items-center gap-3">
                {logoDataUrl ? (
                  <img
                    src={logoDataUrl}
                    alt=""
                    className="w-12 h-12 rounded-lg object-contain border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 flex-shrink-0"
                  />
                ) : (
                  <div className="w-12 h-12 rounded-lg border border-dashed border-gray-300 dark:border-navy-600 bg-gray-50 dark:bg-navy-700 flex items-center justify-center flex-shrink-0">
                    <ImagePlus className="w-5 h-5 text-gray-300 dark:text-navy-500" />
                  </div>
                )}
                <div className="flex gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      void pickLogo();
                    }}
                    className="px-3 py-1.5 text-xs font-heading font-bold uppercase tracking-wide rounded-lg border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 text-gray-700 dark:text-gray-300 hover:bg-gray-50 dark:hover:bg-navy-600 transition"
                  >
                    {t("worldEditor.chooseLogo")}
                  </button>
                  {editingTeam.logo && (
                    <button
                      type="button"
                      onClick={() => {
                        clearLogo();
                      }}
                      className="px-2 py-1.5 text-xs rounded-lg border border-gray-200 dark:border-navy-600 text-gray-400 hover:text-red-500 dark:hover:text-red-400 transition"
                    >
                      <X className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              </div>
            </div>
          )}

          <LabeledInput
            label={t("worldEditor.teamFoundedYear")}
            type="number"
            value={editingTeam.foundedYear?.toString() ?? ""}
            onChange={(v) => {
              if (!v) return updateField("foundedYear", null);
              const year = Number(v);
              if (Number.isInteger(year) && year >= 0 && year <= WIRE_MAX.u32) {
                updateField("foundedYear", year);
              }
            }}
            placeholder="e.g. 1892"
          />
          <LabeledInput
            label={t("worldEditor.teamCity")}
            value={editingTeam.city}
            onChange={(v) => updateField("city", v)}
          />
          <CountryCombobox
            label={t("worldEditor.teamCountry")}
            value={editingTeam.country}
            onChange={(v) => updateField("country", v)}
          />
          <LabeledSelect
            label={t("worldEditor.teamPlayStyle")}
            value={editingTeam.playStyle}
            options={PLAY_STYLES}
            optionLabels={Object.fromEntries(
              PLAY_STYLES.map((style) => [style, t(`common.playStyles.${style}`)]),
            )}
            onChange={(v) => updateField("playStyle", v)}
          />
          <LabeledInput
            label={t("worldEditor.teamStadium")}
            value={editingTeam.stadiumName}
            onChange={(v) => updateField("stadiumName", v)}
          />

          <div className="flex gap-3">
            <div className="flex flex-col gap-1 flex-1">
              <label
                id={`${colorId}-Primary`}
                htmlFor={`${colorId}-Primary-value`}
                className="text-[10px] font-heading font-bold uppercase tracking-[0.18em] text-gray-500 dark:text-gray-400"
              >
                {t("worldEditor.teamPrimaryColor")}
              </label>
              <div className="flex items-center gap-2">
                <input
                  type="color"
                  aria-labelledby={`${colorId}-Primary`}
                  value={
                    TEAM_COLOR.test(editingTeam.colors.primary)
                      ? editingTeam.colors.primary
                      : "#000000"
                  }
                  onChange={(e) =>
                    updateField("colors", { ...editingTeam.colors, primary: e.target.value })
                  }
                  className="w-9 h-9 rounded-lg border border-gray-200 dark:border-navy-600 cursor-pointer p-0.5 bg-white dark:bg-navy-700 flex-shrink-0"
                />
                <input
                  type="text"
                  id={`${colorId}-Primary-value`}
                  value={editingTeam.colors.primary}
                  onChange={(e) =>
                    updateField("colors", { ...editingTeam.colors, primary: e.target.value })
                  }
                  className="flex-1 rounded-lg border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 px-3 py-2 text-sm text-gray-900 dark:text-white focus:outline-hidden focus:ring-2 focus:ring-primary-400 transition font-mono"
                  placeholder="#cc0000"
                />
              </div>
            </div>
            <div className="flex flex-col gap-1 flex-1">
              <label
                id={`${colorId}-Secondary`}
                htmlFor={`${colorId}-Secondary-value`}
                className="text-[10px] font-heading font-bold uppercase tracking-[0.18em] text-gray-500 dark:text-gray-400"
              >
                {t("worldEditor.teamSecondaryColor")}
              </label>
              <div className="flex items-center gap-2">
                <input
                  type="color"
                  aria-labelledby={`${colorId}-Secondary`}
                  value={
                    TEAM_COLOR.test(editingTeam.colors.secondary)
                      ? editingTeam.colors.secondary
                      : "#ffffff"
                  }
                  onChange={(e) =>
                    updateField("colors", { ...editingTeam.colors, secondary: e.target.value })
                  }
                  className="w-9 h-9 rounded-lg border border-gray-200 dark:border-navy-600 cursor-pointer p-0.5 bg-white dark:bg-navy-700 flex-shrink-0"
                />
                <input
                  type="text"
                  id={`${colorId}-Secondary-value`}
                  value={editingTeam.colors.secondary}
                  onChange={(e) =>
                    updateField("colors", { ...editingTeam.colors, secondary: e.target.value })
                  }
                  className="flex-1 rounded-lg border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 px-3 py-2 text-sm text-gray-900 dark:text-white focus:outline-hidden focus:ring-2 focus:ring-primary-400 transition font-mono"
                  placeholder="#ffffff"
                />
              </div>
            </div>
          </div>

          {/* Kit pattern selector */}
          <div className="flex flex-col gap-1.5">
            <label className={labelClass}>{t("worldEditor.teamKitPattern")}</label>
            <div className="flex gap-2 flex-wrap">
              {choicesIncludingWritten(KIT_PATTERNS, writtenPattern).map((pattern) => {
                const isSelected = writtenPattern === pattern;
                return (
                  <button
                    key={pattern}
                    type="button"
                    aria-pressed={isSelected}
                    onClick={() => updateField("kitPattern", pattern)}
                    title={pattern}
                    className={`${choiceContrast(isSelected)} flex flex-col items-center gap-1 p-2 rounded-xl border transition-all ${
                      isSelected
                        ? "border-primary-400 dark:border-primary-500 bg-primary-50 dark:bg-primary-500/10"
                        : "border-gray-200 dark:border-navy-600 hover:border-gray-300 dark:hover:border-navy-500"
                    }`}
                  >
                    <JerseyIcon
                      primaryColor={editingTeam.colors.primary || "#cc0000"}
                      secondaryColor={editingTeam.colors.secondary || "#ffffff"}
                      pattern={pattern as KitPattern}
                      size="sm"
                    />
                    <span className="text-[9px] font-heading font-bold uppercase tracking-wide text-gray-500 dark:text-gray-400">
                      {pattern === "HalfAndHalf" ? "½+½" : pattern || '""'}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          <div className="flex flex-col gap-2">
            <div className="grid grid-cols-2 gap-3">
              <LabeledInput
                label={t("worldEditor.teamRepMin")}
                value={repMin}
                type="number"
                help={t("worldEditor.help.teamReputationRange")}
                onChange={(v) => {
                  setRepMin(v);
                  updateField(
                    "reputationRange",
                    makeRange(parseRangeBound(v), parseRangeBound(repMax)),
                  );
                }}
              />
              <LabeledInput
                label={t("worldEditor.teamRepMax")}
                value={repMax}
                type="number"
                onChange={(v) => {
                  setRepMax(v);
                  updateField(
                    "reputationRange",
                    makeRange(parseRangeBound(repMin), parseRangeBound(v)),
                  );
                }}
              />
            </div>
            {reputationReadout && (
              <p className="text-[11px] text-gray-500 dark:text-gray-400" aria-live="polite">
                {reputationReadout}
              </p>
            )}
            <div className="grid grid-cols-2 gap-3">
              <LabeledInput
                label={t("worldEditor.teamFinMin")}
                value={finMin}
                type="number"
                help={t("worldEditor.help.teamFinanceRange")}
                onChange={(v) => {
                  setFinMin(v);
                  updateField(
                    "financeRange",
                    makeRange(parseRangeBound(v), parseRangeBound(finMax)),
                  );
                }}
              />
              <LabeledInput
                label={t("worldEditor.teamFinMax")}
                value={finMax}
                type="number"
                onChange={(v) => {
                  setFinMax(v);
                  updateField(
                    "financeRange",
                    makeRange(parseRangeBound(finMin), parseRangeBound(v)),
                  );
                }}
              />
            </div>
            {budgetReadout && (
              <p className="text-[11px] text-gray-500 dark:text-gray-400" aria-live="polite">
                {budgetReadout}
              </p>
            )}
          </div>
        </div>

        <button
          type="button"
          onClick={onSave}
          disabled={isBusy || !editingTeam.id}
          className="w-full py-3 bg-primary-700 hover:bg-primary-800 text-on-brand rounded-xl font-heading font-bold uppercase tracking-wide transition-all disabled:opacity-60 disabled:cursor-not-allowed flex items-center justify-center gap-2"
        >
          {isBusy ? (
            <Spinner decorative className="w-4 h-4 border-2 border-current" />
          ) : (
            <CheckCircle className="w-4 h-4" />
          )}
          {t("worldEditor.saveTeam")}
        </button>
      </div>
      <div className="w-52 flex-shrink-0 sticky top-0">
        <TeamPreviewCard team={editingTeam} logoDataUrl={logoDataUrl} />
      </div>
    </div>
  );
}
