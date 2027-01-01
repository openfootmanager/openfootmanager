import { useTranslation } from "react-i18next";

import type { PendingAnswer } from "../../hooks/useFinalTable";
import { RetryButton } from "../RetryButton";
import { Card, CardBody } from "../ui";

/** In the place of a final table that is on its way or failed: the new season's would be all zeros. */
export default function FinalTablePending({ answer }: { answer: PendingAnswer }) {
  const { t } = useTranslation();

  return (
    <Card>
      <CardBody>
        {answer.status === "loading" ? (
          <p role="status" className="py-6 text-center text-body text-fg-muted">
            {t("common.loading")}
          </p>
        ) : (
          <p
            role="alert"
            className="flex flex-wrap items-center justify-center gap-2 py-6 text-body text-fg-muted"
          >
            <span>{t("playerProfile.loadFailed")}</span>
            <RetryButton tone="panel" onRetry={answer.retry}>
              {t("common.retry")}
            </RetryButton>
          </p>
        )}
      </CardBody>
    </Card>
  );
}
