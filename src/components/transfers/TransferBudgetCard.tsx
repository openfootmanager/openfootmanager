import { useTransferBudget } from "../../hooks/useTransferBudget";
import { useTranslation } from "react-i18next";
import { formatExactMoney } from "../../lib/helpers";

interface TransferBudgetCardProps {
  teamId: string;
  revision: object;
}

/** Reads the backend's reservation ledger again after each career mutation. */
export function TransferBudgetCard({ teamId, revision }: TransferBudgetCardProps) {
  const { t } = useTranslation();
  const { current, failed } = useTransferBudget(teamId, revision);
  return (
    <div className="rounded-xl bg-panel px-4 py-2 text-center" aria-live="polite">
      {failed ? (
        <p className="text-body text-danger">{t("finances.snapshotLoadFailed")}</p>
      ) : (
        <dl>
          <dt className="text-caption text-fg-muted">{t("finances.availableTransferBudget")}</dt>
          <dd className="font-heading text-heading font-bold text-fg tabular-nums">
            {current ? formatExactMoney(current.available) : t("common.loading")}
          </dd>
          <dt className="text-caption text-fg-muted">{t("finances.committedTransferFees")}</dt>
          <dd className="text-body text-fg tabular-nums">
            {current ? formatExactMoney(current.committed) : t("common.loading")}
          </dd>
        </dl>
      )}
    </div>
  );
}
