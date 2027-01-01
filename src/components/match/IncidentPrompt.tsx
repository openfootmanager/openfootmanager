import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button, Dialog } from "../ui";
import { GoalkeeperPicker } from "./GoalkeeperPicker";
import type { PendingIncident } from "./incidents";
import type { OpensOn } from "./substitutions/SubstitutionsDialog";

interface IncidentPromptProps {
  incident: PendingIncident;
  /** The substitutions dialog can't be opened any more, so nothing that needs it is offered. */
  subsClosed: boolean;
  numberOf: (playerId: string) => number | undefined;
  onOpenSubstitutions: (opensOn: OpensOn) => void;
  onPutInGoal: (playerId: string) => Promise<void>;
  onPlayOn: () => void;
}

/** What the side is left with, in the words of what can still be done about it. */
function consequenceKey({ canSubstitute, departures, substitutionsLeft }: PendingIncident): string {
  if (canSubstitute) {
    return departures.some((departure) => departure.kind === "SeriousInjury")
      ? "match.incident.withoutASubstitution"
      : "match.incident.youPlayOnWith";
  }
  return substitutionsLeft === 0
    ? "match.incident.noSubstitutionsLeft"
    : "match.incident.nobodyCanComeOn";
}

/**
 * The stop when the manager's side has lost a player: who went off, and what can be done. It can be
 * dismissed, which plays on with the players left, except while nobody is in goal: the engine does
 * not play a minute then, so the prompt stays and says why.
 */
export function IncidentPrompt({
  incident,
  subsClosed,
  numberOf,
  onOpenSubstitutions,
  onPutInGoal,
  onPlayOn,
}: IncidentPromptProps) {
  const { t } = useTranslation();
  const titleId = useId();
  const textId = useId();
  const panelRef = useRef<HTMLDivElement>(null);
  const [choosingKeeper, setChoosingKeeper] = useState(false);
  const { departures, needsKeeper, reserveKeepers, comingOffId, canSubstitute } = incident;
  const onlyReserve = reserveKeepers.length === 1 ? reserveKeepers[0] : undefined;
  const sentOff = departures.some((departure) => departure.kind === "SentOff");
  const injured = departures.some((departure) => departure.kind === "SeriousInjury");
  const players = incident.onThePitch.length;
  const isPicking = needsKeeper && choosingKeeper;

  // The first thing that can be done, each time the choices change.
  useEffect(() => {
    panelRef.current?.querySelector<HTMLElement>("input, button")?.focus();
  }, [isPicking, needsKeeper]);

  let substitution = t("match.makeSubstitution");
  if (needsKeeper && onlyReserve) {
    substitution = t("match.incident.bringOn", { player: onlyReserve.name });
  } else if (needsKeeper && reserveKeepers.length > 1) {
    substitution = t("match.incident.bringOnAReserveKeeper");
  }

  // Without a reserve goalkeeper no substitution fills the goal, so the main button is the one that does.
  const onlyAnOutfielderCan = needsKeeper && reserveKeepers.length === 0;
  const substitute = canSubstitute && !subsClosed && (
    <Button
      type="button"
      variant={onlyAnOutfielderCan ? "outline" : "primary"}
      onClick={() =>
        onOpenSubstitutions({
          comingOffId,
          previewId: needsKeeper ? onlyReserve?.id : undefined,
        })
      }
    >
      {substitution}
    </Button>
  );
  const putInGoal = needsKeeper && (
    <Button
      type="button"
      variant={onlyAnOutfielderCan ? "primary" : "outline"}
      onClick={() => setChoosingKeeper(true)}
    >
      {t("match.incident.putInGoal")}
    </Button>
  );

  return (
    <Dialog
      role="alertdialog"
      labelledBy={titleId}
      describedBy={textId}
      panelRef={panelRef}
      onClose={needsKeeper ? undefined : onPlayOn}
      className="flex max-h-full w-full max-w-lg flex-col gap-4 rounded-xl p-5"
    >
      <h2 id={titleId} className="font-heading text-heading font-semibold">
        {departures.length === 0
          ? t("match.incident.emptyGoal")
          : departures.map(({ playerId, kind, name, minute }) => (
              <span key={playerId} className="block">
                {kind === "SentOff"
                  ? t("match.incident.sentOff", { player: name, minute })
                  : t("match.incident.injured", { player: name, minute })}
              </span>
            ))}
      </h2>
      <div id={textId} className="text-body text-fg-muted">
        {needsKeeper ? (
          <>
            <p>{t("match.incident.keeperNeeded")}</p>
            {reserveKeepers.length === 0 && <p>{t("match.incident.noReserveKeeper")}</p>}
            {incident.facesAPenalty && <p>{t("match.incident.facesAPenalty")}</p>}
          </>
        ) : (
          <p>{t(consequenceKey(incident), { players })}</p>
        )}
      </div>
      {isPicking ? (
        <GoalkeeperPicker
          players={incident.onThePitch}
          numberOf={numberOf}
          onConfirm={onPutInGoal}
          onBack={() => setChoosingKeeper(false)}
        />
      ) : (
        <div className="flex flex-col gap-2">
          {onlyAnOutfielderCan && putInGoal}
          {substitute}
          {!onlyAnOutfielderCan && putInGoal}
          {!needsKeeper && sentOff && !subsClosed && (
            <Button
              type="button"
              variant="outline"
              onClick={() => onOpenSubstitutions({ tab: "shape" })}
            >
              {t("match.incident.changeShape")}
            </Button>
          )}
          {!needsKeeper && (
            <Button type="button" variant="outline" onClick={onPlayOn}>
              {injured && canSubstitute
                ? t("match.incident.playOnWith", { players })
                : t("match.continue")}
            </Button>
          )}
        </div>
      )}
    </Dialog>
  );
}
