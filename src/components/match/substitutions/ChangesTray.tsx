// The tray at the foot of the substitutions screen: what is staged, and what to do with it.
//
// Nothing in it reaches the engine: Confirm hands the plan to the screen, which sends it. Leaving
// with changes staged is answered here too, so a close never loses them silently.
import { X } from "lucide-react";
import { type KeyboardEvent, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { resolveBackendError } from "../../../utils/backendI18n";
import { Badge, Button } from "../../ui";
import type { ConfirmOutcome } from "./confirmChanges";
import type { StagedChange } from "./stagedChanges";

export interface TrayLine {
  change: StagedChange;
  /** The change in words: who comes off and on, or whose role becomes what. */
  text: string;
  /** The facts that go with it (condition, line); empty when there are none. */
  facts: string;
}

export interface ChangesTrayProps {
  lines: TrayLine[];
  /** Substitutions the match still has once the staged ones are made. */
  substitutionsLeft: number;
  /** How the last confirmation went, when it stopped short. */
  outcome: ConfirmOutcome | null;
  busy: boolean;
  /** Something the plan depends on is not answered yet: it cannot be confirmed for now. */
  confirmBlocked: boolean;
  leaving: boolean;
  onUnstage: (change: StagedChange) => void;
  onConfirm: () => void;
  onDiscardAll: () => void;
  onLeaveConfirm: () => void;
  onLeaveDiscard: () => void;
  onLeaveKeep: () => void;
}

const ALERT_CLASS =
  "flex flex-wrap items-center gap-2 rounded-lg border border-warning-solid bg-warning-tint px-3 py-2 text-body text-fg";

export function ChangesTray({
  lines,
  substitutionsLeft,
  outcome,
  busy,
  confirmBlocked,
  leaving,
  onUnstage,
  onConfirm,
  onDiscardAll,
  onLeaveConfirm,
  onLeaveDiscard,
  onLeaveKeep,
}: ChangesTrayProps) {
  const { t } = useTranslation();
  const leaveTitle = t("substitutions.leaveTitle", { count: lines.length });
  // The prompt takes focus when it opens: the close button that asked for it is outside it, and the
  // footer it replaces may have held focus.
  // When it goes away (Keep editing), the focus it held goes to the first control the tray shows
  // again, not to the page body, so the next Tab continues from inside the dialog.
  const prompt = useRef<HTMLDivElement>(null);
  const tray = useRef<HTMLElement>(null);
  const wasLeaving = useRef(false);
  useEffect(() => {
    if (leaving) {
      prompt.current?.querySelector<HTMLButtonElement>("[data-keep-editing]")?.focus();
    } else if (wasLeaving.current) {
      tray.current?.querySelector<HTMLButtonElement>("header button:not([disabled])")?.focus();
    }
    wasLeaving.current = leaving;
  }, [leaving]);

  // Delete (or Backspace) on a line's own button takes that line back, as its X does.
  const takeBackOnDelete = (event: KeyboardEvent, change: StagedChange) => {
    if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      if (!busy) onUnstage(change);
    }
  };

  return (
    <section
      ref={tray}
      className="flex shrink-0 flex-col gap-2 rounded-xl border border-line bg-panel p-3"
    >
      <header className="flex flex-wrap items-center gap-2">
        <h3 className="font-heading text-lead font-semibold uppercase tracking-label">
          {t("substitutions.changesTitle")}
        </h3>
        <Badge variant="primary" size="sm">
          {t("substitutions.stagedCount", { count: lines.length })}
        </Badge>
        <span className="text-caption text-fg-subtle">
          {t("substitutions.leftAfter", { count: substitutionsLeft })}
        </span>
        {leaving ? null : (
          <div className="ml-auto flex items-center gap-2">
            <Button
              size="sm"
              variant="outline"
              disabled={busy || lines.length === 0}
              onClick={onDiscardAll}
            >
              {t("substitutions.discardAll")}
            </Button>
            <Button
              size="sm"
              disabled={busy || confirmBlocked || lines.length === 0}
              onClick={onConfirm}
            >
              {t("substitutions.confirmCount", { count: lines.length })}
            </Button>
          </div>
        )}
      </header>

      {outcome?.refused ? (
        <p role="alert" className={ALERT_CLASS}>
          <span className="font-semibold">
            {t("substitutions.appliedOf", {
              applied: outcome.appliedCount,
              total: outcome.total,
            })}
          </span>
          <span>{resolveBackendError(outcome.refused.reason)}</span>
        </p>
      ) : null}

      {leaving ? (
        <div ref={prompt} role="alertdialog" aria-label={leaveTitle} className={ALERT_CLASS}>
          <span className="min-w-0 flex-1 font-semibold">{leaveTitle}</span>
          <Button size="sm" disabled={busy || confirmBlocked} onClick={onLeaveConfirm}>
            {t("substitutions.confirmAndClose")}
          </Button>
          <Button size="sm" variant="outline" disabled={busy} onClick={onLeaveDiscard}>
            {t("substitutions.discard")}
          </Button>
          <Button
            size="sm"
            variant="outline"
            disabled={busy}
            data-keep-editing
            onClick={onLeaveKeep}
          >
            {t("substitutions.keepEditing")}
          </Button>
        </div>
      ) : null}

      <div className="max-h-28 overflow-y-auto">
        {lines.length === 0 ? (
          <p className="py-2 text-body text-fg-muted">{t("substitutions.nothingStaged")}</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {lines.map(({ change, text, facts }) => (
              <li
                key={JSON.stringify(change)}
                className="flex items-center gap-2 rounded-md px-2 py-1 hover:bg-hover"
              >
                <span className="min-w-0 flex-1">
                  <span className="font-semibold tabular-nums">{text}</span>
                  {facts ? <span className="ml-2 text-caption text-fg-subtle">{facts}</span> : null}
                </span>
                <button
                  type="button"
                  aria-label={t("substitutions.removeChange", { change: text })}
                  disabled={busy}
                  onClick={() => onUnstage(change)}
                  onKeyDown={(event) => takeBackOnDelete(event, change)}
                  className="rounded-md p-1 text-fg-muted hover:bg-hover hover:text-fg focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-50"
                >
                  <X aria-hidden="true" className="size-4" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
