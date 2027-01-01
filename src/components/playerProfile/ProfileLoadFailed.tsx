import { RetryButton } from "../RetryButton";

type TranslateFn = (key: string, options?: Record<string, string | number>) => string;

/**
 * What the profile shows where an answer about the player failed to load: "Couldn't load" and a
 * retry. Never the empty state that means the club knows nothing (`useKnowledgeAnswer`).
 */
export default function ProfileLoadFailed({ t, onRetry }: { t: TranslateFn; onRetry: () => void }) {
  return (
    <p className="mb-3 flex flex-wrap items-center gap-2 text-caption text-fg-muted">
      <span>{t("playerProfile.loadFailed")}</span>
      <RetryButton onRetry={onRetry}>{t("common.retry")}</RetryButton>
    </p>
  );
}
