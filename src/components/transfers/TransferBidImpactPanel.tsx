import { useTranslation } from "react-i18next";

import {
  formatExactMoney,
  formatFigureOrRange,
  formatWeeklyWage,
  formatWeeklyWageOrRange,
} from "../../lib/helpers";
import type { TransferBidProjectionData } from "../../services/transfersService";

/** What the bid would do to the club's budget, balance and wage bill, and what stops it. */
export default function TransferBidImpactPanel({
  projection: bidProjection,
}: {
  projection: TransferBidProjectionData["projection"];
}) {
  const { t } = useTranslation();

  return (
    <div className="rounded-lg border border-line bg-panel p-3 mb-3 space-y-2">
      <p className="text-caption font-heading font-bold uppercase tracking-label text-fg-muted">
        {t("transfers.bidImpactTitle")}
      </p>
      <p className="text-caption text-fg-muted">
        {t(
          bidProjection.pending_registration_date
            ? "transfers.bidImpactTransferBudgetDeferred"
            : "transfers.bidImpactTransferBudget",
          {
            before: formatExactMoney(bidProjection.transfer_budget_before),
            after: formatExactMoney(bidProjection.transfer_budget_after),
            date: bidProjection.pending_registration_date ?? "",
          },
        )}
      </p>
      <p className="text-caption text-fg-muted">
        {t(
          bidProjection.pending_registration_date
            ? "transfers.bidImpactBalanceDeferred"
            : "transfers.bidImpactBalance",
          {
            before: formatExactMoney(bidProjection.finance_before),
            after: formatExactMoney(bidProjection.finance_after),
            date: bidProjection.pending_registration_date ?? "",
          },
        )}
      </p>
      <p className="text-caption text-fg-muted">
        {t("transfers.bidImpactWageBill", {
          before: formatWeeklyWage(bidProjection.current_weekly_wage_spend),
          after: formatWeeklyWageOrRange(
            bidProjection.projected_weekly_wage_spend,
            bidProjection.projected_weekly_wage_spend_to,
          ),
        })}
      </p>
      <p className="text-caption text-fg-muted">
        {t("transfers.bidImpactWeeklyWageBudget", {
          budget: formatWeeklyWage(bidProjection.weekly_wage_budget),
        })}
      </p>
      <p className="text-caption text-fg-muted">
        {t("transfers.bidImpactIncomingWage", {
          wage: formatWeeklyWageOrRange(
            bidProjection.incoming_player_weekly_wage,
            bidProjection.incoming_player_weekly_wage_to,
          ),
        })}
      </p>
      <p className="text-caption text-fg-muted">
        {t("transfers.bidImpactWagePressure", {
          percent: formatFigureOrRange(
            bidProjection.projected_wage_budget_usage_pct,
            bidProjection.projected_wage_budget_usage_pct_to,
            String,
          ),
        })}
      </p>
      {bidProjection.exceeds_transfer_budget ? (
        <p className="text-caption text-danger">{t("transfers.bidImpactOverTransferBudget")}</p>
      ) : null}
      {bidProjection.blocked_by_wage_policy ? (
        <p className="text-caption text-danger">{t("transfers.bidImpactOverWagePolicy")}</p>
      ) : null}
      {bidProjection.may_be_blocked_by_wage_policy ? (
        <p className="text-caption text-warning">{t("transfers.bidImpactMayBreakWagePolicy")}</p>
      ) : null}
      {bidProjection.exceeds_finance ? (
        <p className="text-caption text-danger">{t("transfers.bidImpactOverBalance")}</p>
      ) : null}
    </div>
  );
}
