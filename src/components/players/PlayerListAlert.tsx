import { useTranslation } from "react-i18next";
import { RetryButton } from "../RetryButton";

interface PlayerListAlertProps {
  message: string;
  /** Only the search can be repeated here. A scout or listing needs its own action. */
  onRetry?: () => void;
  surface?: "page" | "panel";
}

export default function PlayerListAlert({ message, onRetry, surface }: PlayerListAlertProps) {
  const { t } = useTranslation();
  return (
    <div className="mb-3 flex flex-wrap items-center gap-2">
      <p
        role="alert"
        className="rounded-lg border border-line bg-danger-tint px-4 py-2 text-body font-medium text-danger"
      >
        {message}
      </p>
      {onRetry && (
        <RetryButton onRetry={onRetry} description={message} tone={surface}>
          {t("common.retry")}
        </RetryButton>
      )}
    </div>
  );
}
