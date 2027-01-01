import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { resolveBackendError } from "../../utils/backendI18n";
import { translatePositionAbbreviation, translatePositionLabel } from "../squad/SquadTab.helpers";
import { Button, PositionBadge } from "../ui";
import type { EnginePlayerData } from "./types";

/** What decides how well a player keeps goal, in the words the rest of the game uses for it. */
const KEEPING = ["handling", "reflexes", "positioning"] as const;

interface GoalkeeperPickerProps {
  players: readonly EnginePlayerData[];
  numberOf: (playerId: string) => number | undefined;
  /** Rejects with the engine's refusal. */
  onConfirm: (playerId: string) => Promise<void>;
  onBack: () => void;
}

/** Which player on the pitch goes in goal: chosen first, then confirmed. Nobody is recommended. */
export function GoalkeeperPicker({ players, numberOf, onConfirm, onBack }: GoalkeeperPickerProps) {
  const { t } = useTranslation();
  const name = useId();
  const headingId = useId();
  const [chosenId, setChosenId] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);
  const chosen = players.find((player) => player.id === chosenId);
  const choicesRef = useRef<HTMLDivElement>(null);

  // Everything is disabled while the choice is sent, which drops the focus to the page. After a
  // refusal the next thing to do is to choose again, so it goes back to the choice.
  useEffect(() => {
    if (!refusal || sending) return;
    const choices = choicesRef.current;
    const chosenRadio = choices?.querySelector<HTMLInputElement>("input:checked");
    (chosenRadio ?? choices?.querySelector("input"))?.focus();
  }, [refusal, sending]);

  async function confirm() {
    if (!chosen) return;
    setSending(true);
    setRefusal(null);
    try {
      await onConfirm(chosen.id);
    } catch (error) {
      console.error("Putting a player in goal failed:", error);
      setRefusal(resolveBackendError(error));
    } finally {
      setSending(false);
    }
  }

  return (
    <>
      <div
        ref={choicesRef}
        role="radiogroup"
        aria-labelledby={headingId}
        className="flex min-h-0 flex-1 flex-col gap-2"
      >
        <h3 id={headingId} className="font-heading text-lead font-semibold">
          {t("match.incident.whoGoesInGoal")}
        </h3>
        <div className="min-h-0 flex-1 overflow-y-auto rounded-lg border border-line">
          {players.map((player) => (
            <label
              key={player.id}
              className="grid cursor-pointer grid-cols-[1rem_1.5rem_2.75rem_minmax(0,1fr)] items-center gap-2 border-b border-line px-3 py-1.5 last:border-b-0 hover:bg-hover has-checked:bg-selected-tint has-focus-visible:ring-2 has-focus-visible:ring-inset has-focus-visible:ring-focus"
            >
              <input
                type="radio"
                name={name}
                value={player.id}
                checked={player.id === chosenId}
                disabled={sending}
                onChange={() => setChosenId(player.id)}
                className="size-4 accent-selected focus:outline-hidden"
              />
              <span className="text-right text-body tabular-nums text-fg-muted">
                {numberOf(player.id) ?? ""}
              </span>
              <span className="flex">
                <PositionBadge
                  position={player.position}
                  label={translatePositionAbbreviation(t, player.position)}
                  name={translatePositionLabel(t, player.position)}
                />
              </span>
              <span className="min-w-0">
                <span className="block truncate text-body font-semibold" title={player.name}>
                  {player.name}
                </span>
                <span className="block text-caption text-fg-muted">
                  {KEEPING.map((attribute) =>
                    t("common.namedRating", {
                      name: t(`common.attributes.${attribute}`),
                      value: player[attribute],
                    }),
                  ).join(" · ")}
                </span>
              </span>
            </label>
          ))}
        </div>
      </div>
      {refusal && (
        <p role="alert" className="text-body text-danger">
          {refusal}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" variant="ghost" onClick={onBack} disabled={sending}>
          {t("common.back")}
        </Button>
        <Button type="button" onClick={confirm} disabled={!chosen || sending}>
          {chosen
            ? t("match.incident.confirmInGoal", { player: chosen.name })
            : t("match.incident.putInGoal")}
        </Button>
      </div>
    </>
  );
}
