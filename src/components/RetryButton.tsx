import { type ReactNode, useId } from "react";
import { CHROME_FOCUS_RING, PAGE_FOCUS_RING } from "./ui/focusRing";

/** The surface a retry sits on: a page-coloured card, or the hero's always-dark chrome. */
type RetryTone = "page" | "chrome";

const TONE_CLASSES: Record<RetryTone, string> = {
  page: `text-fg hover:text-fg-muted ${PAGE_FOCUS_RING}`,
  chrome: `text-chrome-fg hover:text-chrome-fg-muted ${CHROME_FOCUS_RING}`,
};

/**
 * A retry for an answer that failed to load: one look on every surface, its colours the surface's.
 * Its accessible name is its visible text, so a voice-control user can say what they see (WCAG
 * 2.5.3); `description` says what is retried, as the button's description.
 */
export function RetryButton({
  onRetry,
  description,
  tone = "page",
  children,
}: {
  onRetry: () => void;
  /** What is retried, when the visible text does not say: read as the button's description. */
  description?: string;
  tone?: RetryTone;
  children: ReactNode;
}) {
  const descriptionId = useId();
  return (
    <>
      <button
        type="button"
        onClick={onRetry}
        aria-describedby={description ? descriptionId : undefined}
        className={`rounded font-semibold underline underline-offset-2 ${TONE_CLASSES[tone]}`}
      >
        {children}
      </button>
      {description ? (
        <span id={descriptionId} className="sr-only">
          {description}
        </span>
      ) : null}
    </>
  );
}
