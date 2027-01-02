import { useTranslation } from "react-i18next";

import type { GamePlayerData, TeamData } from "../../store/gameStore";
import type { FreeAgentContractProjection } from "../../services/freeAgentService";
import { MAX_CONTRACT_YEARS } from "../../store/generated/GameRules";
import type { VisibleExpectedWage } from "../../store/generated/VisibleExpectedWage";
import type { NegotiationFeedbackPanelData } from "../NegotiationFeedbackPanel";
import NegotiationFeedbackPanel from "../NegotiationFeedbackPanel";
import { Dialog } from "../ui";
import {
  formatExactMoney,
  formatMarketValue,
  formatWeeklyWageOrRange,
  getTeamName,
} from "../../lib/helpers";
import { runwayLabel } from "../../lib/finance";
import { naturalPositionOf } from "../../lib/positions";
import PlayerPositionBadge from "../PlayerPositionBadge";

export interface FreeAgentContractFormProps {
  player: GamePlayerData;
  teams: TeamData[];
  wage: string;
  onWageChange: (value: string) => void;
  /** What he would ask as far as the club can tell; null until the backend answers. */
  expectedWage: VisibleExpectedWage | null;
  contractLength: string;
  onContractLengthChange: (value: string) => void;
  projection: FreeAgentContractProjection | null;
  feedback: NegotiationFeedbackPanelData | null | undefined;
  statusMessage: string | null;
  statusClassName: string;
  submitting: boolean;
  submitDisabled: boolean;
  showPlayerSummary?: boolean;
  onSubmit: () => void;
  onClose: () => void;
}

type FreeAgentContractModalProps = FreeAgentContractFormProps;

export function FreeAgentContractForm({
  player,
  teams,
  wage,
  onWageChange,
  expectedWage,
  contractLength,
  onContractLengthChange,
  projection,
  feedback,
  statusMessage,
  statusClassName,
  submitting,
  submitDisabled,
  showPlayerSummary = true,
  onSubmit,
  onClose,
}: FreeAgentContractFormProps) {
  const { t } = useTranslation();
  const titleId = `free-agent-contract-title-${player.id}`;

  return (
    <>
      <h3
        id={titleId}
        className="text-sm font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 mb-3"
      >
        {t("transfers.offerContract")}
      </h3>
      {showPlayerSummary ? (
        <div className="flex items-center gap-3 mb-4">
          <PlayerPositionBadge position={naturalPositionOf(player)} />
          <div>
            <p className="font-semibold text-sm text-gray-800 dark:text-gray-200">
              {player.full_name}
            </p>
            <p className="text-xs text-gray-400">
              {getTeamName(teams, player.team_id, t)} •{" "}
              {t("transfers.playerValue", {
                value: formatMarketValue(
                  player.market_value,
                  player.market_value_to,
                  formatExactMoney,
                ),
              })}
            </p>
          </div>
        </div>
      ) : null}

      <label
        htmlFor="free-agent-wage"
        className="text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 mb-1 block"
      >
        {t("playerProfile.renewalWage")}
      </label>
      <input
        id="free-agent-wage"
        type="number"
        min="0"
        step="1000"
        value={wage}
        onChange={(event) => onWageChange(event.target.value)}
        aria-describedby={expectedWage ? "free-agent-expected-wage" : undefined}
        className="w-full px-3 py-2 rounded-lg bg-gray-50 dark:bg-navy-700 border border-gray-200 dark:border-navy-600 text-sm text-gray-800 dark:text-gray-200 mb-1 focus:outline-hidden focus:ring-2 focus:ring-primary-500/50"
      />
      <p id="free-agent-expected-wage" className="text-caption text-fg-muted mb-3">
        {expectedWage
          ? t("transfers.expectedWage", {
              wage: formatWeeklyWageOrRange(expectedWage.from, expectedWage.to),
            })
          : null}
      </p>

      <label
        htmlFor="free-agent-years"
        className="text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 mb-1 block"
      >
        {t("playerProfile.renewalLength")}
      </label>
      <input
        id="free-agent-years"
        type="number"
        min="1"
        max={String(MAX_CONTRACT_YEARS)}
        step="1"
        value={contractLength}
        onChange={(event) => onContractLengthChange(event.target.value)}
        className="w-full px-3 py-2 rounded-lg bg-gray-50 dark:bg-navy-700 border border-gray-200 dark:border-navy-600 text-sm text-gray-800 dark:text-gray-200 mb-3 focus:outline-hidden focus:ring-2 focus:ring-primary-500/50"
      />

      {projection ? (
        <div className="rounded-lg border border-gray-200 dark:border-navy-700 bg-white/70 dark:bg-navy-900/40 p-3 mb-3 space-y-2">
          <p className="text-[11px] font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
            {t("playerProfile.renewalProjectionTitle")}
          </p>
          <p className="text-xs text-gray-600 dark:text-gray-300">
            {t("playerProfile.renewalProjectionWageBill", {
              before: formatExactMoney(projection.current_weekly_wage_spend),
              after: formatExactMoney(projection.projected_weekly_wage_spend),
            })}
          </p>
          <p className="text-xs text-gray-600 dark:text-gray-300">
            {t("playerProfile.renewalProjectionBudgetUsage", {
              before: Math.round(
                (projection.current_annual_wage_bill / Math.max(projection.annual_wage_budget, 1)) *
                  100,
              ),
              after: Math.round(
                (projection.projected_annual_wage_bill /
                  Math.max(projection.annual_wage_budget, 1)) *
                  100,
              ),
            })}
          </p>
          <p className="text-xs text-gray-600 dark:text-gray-300">
            {t("playerProfile.renewalProjectionRunway", {
              before: runwayLabel(t, projection.current_cash_runway_weeks),
              after: runwayLabel(t, projection.projected_cash_runway_weeks),
            })}
          </p>
          {!projection.policy_allows ? (
            <p className="text-xs text-red-600 dark:text-red-300">
              {t("playerProfile.renewalBudgetWarning")}
            </p>
          ) : null}
        </div>
      ) : null}

      <NegotiationFeedbackPanel
        feedback={feedback ?? null}
        titleKey="playerProfile.renewalConversationTitle"
        roundKey="playerProfile.renewalRound"
        patienceKey="playerProfile.renewalPatience"
        tensionKey="playerProfile.renewalTension"
        className="mb-3"
      />

      {statusMessage ? (
        <div
          className={`text-xs font-heading font-bold uppercase tracking-wider mb-3 ${statusClassName}`}
        >
          {statusMessage}
        </div>
      ) : null}

      <div className="flex gap-2">
        <button
          type="button"
          onClick={onSubmit}
          disabled={submitDisabled}
          className="flex-1 py-2 bg-primary-700 hover:bg-primary-800 text-white rounded-lg font-heading font-bold text-sm uppercase tracking-wider transition-colors disabled:opacity-50"
        >
          {submitting ? t("transfers.submitting") : t("playerProfile.renewalSubmit")}
        </button>
        <button
          type="button"
          onClick={onClose}
          className="px-4 py-2 bg-gray-200 dark:bg-navy-700 text-gray-600 dark:text-gray-300 rounded-lg font-heading font-bold text-sm uppercase tracking-wider hover:bg-gray-300 dark:hover:bg-navy-600 transition-colors"
        >
          {t("transfers.close")}
        </button>
      </div>
    </>
  );
}

export default function FreeAgentContractModal(props: FreeAgentContractModalProps) {
  const titleId = `free-agent-contract-title-${props.player.id}`;

  return (
    <Dialog
      labelledBy={titleId}
      onClose={props.onClose}
      dismissOnBackdrop
      className="w-full max-w-sm rounded-xl p-6"
    >
      <FreeAgentContractForm {...props} />
    </Dialog>
  );
}
