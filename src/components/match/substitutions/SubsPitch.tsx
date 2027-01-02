// The pitch of the substitutions screen: the user's eleven, each ringed in the tone of his condition,
// with a mark for a yellow card and for a knock, and who replaces a starter lined up to come off.
//
// It is its own component and leaves `FormationPitch` alone: the pre-match screen keeps that one.
// It reads the slot layout from it, so the two draw a formation the same way.
import { CONTRAST_BOOKING, CONTRAST_CHOSEN, CONTRAST_IDLE } from "../../ui/contrast";
import { Activity } from "lucide-react";
import { useRef } from "react";
import { useTranslation } from "react-i18next";

import type { ConditionStatus } from "../../../store/types";
import { resolveBackendText } from "../../../utils/backendI18n";
import { rovingTarget } from "../../ui/roving";
import { TONE_RING } from "../../ui/ratedTone";
import { layoutFormationSlots } from "../FormationPitch";
import type { EnginePlayerData } from "../types";

export interface SubsPitchProps {
  formation: string;
  /** The eleven, in the engine's slot order. */
  players: EnginePlayerData[];
  /** Those of the eleven who have left it, sent off or injured: their slots are empty. */
  offThePitch: string[];
  /** The backend's condition for a player, in its band and tone; none until it arrives. */
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  /** Cards shown so far, by player id. */
  yellows: Record<string, number>;
  /** The minute each player who took a knock took it, by player id. */
  knocks: Record<string, number>;
  numberOf: (playerId: string) => number | null | undefined;
  /** The bench player each starter lined up to come off is replaced by, by the starter's id. */
  comingOn: Record<string, { name: string; number: number | null | undefined }>;
  selectedId: string | null;
  onSelect: (playerId: string) => void;
}

/** The pitch's own lines, as outlines in the pitch palette. */
function Markings() {
  return (
    <div aria-hidden="true" className="pointer-events-none absolute inset-0">
      <div className="absolute inset-3 border border-pitch-line" />
      <div className="absolute inset-x-3 top-1/2 border-t border-pitch-line" />
      <div className="absolute left-1/2 top-1/2 size-1/4 -translate-x-1/2 -translate-y-1/2 rounded-full border border-pitch-line" />
      <div className="absolute inset-x-1/4 top-3 h-1/6 border border-pitch-line" />
      <div className="absolute inset-x-1/4 bottom-3 h-1/6 border border-pitch-line" />
    </div>
  );
}

export function SubsPitch({
  formation,
  players,
  offThePitch,
  conditionOf,
  yellows,
  knocks,
  numberOf,
  comingOn,
  selectedId,
  onSelect,
}: SubsPitchProps) {
  const { t } = useTranslation();
  const tokens = useRef<(HTMLButtonElement | null)[]>([]);
  const slots = layoutFormationSlots(formation, players, offThePitch);
  // The one tab stop: the selected token, or the first when nothing is selected.
  const selectedIndex = slots.findIndex((slot) => slot.player.id === selectedId);
  const stopIndex = selectedIndex >= 0 ? selectedIndex : 0;

  return (
    <div
      role="group"
      aria-label={t("substitutions.pitchLabel")}
      className="relative size-full overflow-hidden rounded-xl bg-gradient-to-b from-turf-near to-turf-far"
    >
      <Markings />
      {slots.map(({ player, x, y }, index) => {
        const status = conditionOf(player.id);
        const number = numberOf(player.id);
        const replacement = comingOn[player.id];
        const booked = (yellows[player.id] ?? 0) > 0;
        const ring = status ? TONE_RING[status.tone] : "border-line-strong";
        const knockMinute = knocks[player.id];
        const name = [
          player.name,
          status ? resolveBackendText(status.label_key, "") : "",
          String(Math.round(player.condition)),
          booked ? t("match.eventTypes.YellowCard") : "",
          knockMinute === undefined ? "" : t("substitutions.knockAt", { minute: knockMinute }),
          replacement ? t("substitutions.replacedBy", { name: replacement.name }) : "",
        ]
          .filter((part) => part !== "")
          .join(", ");
        return (
          <button
            key={player.id}
            ref={(element) => {
              tokens.current[index] = element;
            }}
            type="button"
            aria-label={name}
            aria-pressed={player.id === selectedId}
            tabIndex={index === stopIndex ? 0 : -1}
            onClick={() => onSelect(player.id)}
            onKeyDown={(event) => {
              const next = rovingTarget(event.key, index, slots.length, { upDown: true });
              if (next !== null) {
                event.preventDefault();
                tokens.current[next]?.focus();
              }
            }}
            style={{ left: `${x}%`, top: `${y}%` }}
            className="group absolute flex w-14 -translate-x-1/2 -translate-y-1/2 flex-col items-center gap-0.5 rounded-lg focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-focus"
          >
            <span
              className={`relative flex size-9 items-center justify-center rounded-full border-4 bg-chrome text-caption font-bold tabular-nums text-chrome-fg ${ring} ${
                replacement ? "border-dashed" : ""
              } ${player.id === selectedId ? "ring-2 ring-on-brand" : ""}`}
            >
              {number ?? player.name.slice(0, 1)}
              {booked ? (
                <span
                  aria-hidden="true"
                  className={`absolute -right-1.5 -top-1.5 h-3.5 w-2.5 rounded-xs bg-warning-solid ${CONTRAST_BOOKING}`}
                />
              ) : null}
              {knockMinute === undefined ? null : (
                <span
                  aria-hidden="true"
                  className="absolute -left-2 -top-2 flex size-4 items-center justify-center rounded-full bg-warning-tint text-warning"
                >
                  <Activity className="size-3" />
                </span>
              )}
              {replacement ? (
                <span className="absolute -top-5 left-1/2 -translate-x-1/2 whitespace-nowrap rounded-md bg-selected-fill px-1.5 text-caption font-bold text-on-brand">
                  {replacement.number == null
                    ? `→ ${replacement.name}`
                    : `→ #${replacement.number}`}
                </span>
              ) : null}
            </span>
            <span
              className={`max-w-14 truncate rounded-xs bg-chrome px-1 text-caption font-bold text-chrome-fg ${player.id === selectedId ? CONTRAST_CHOSEN : CONTRAST_IDLE}`}
            >
              {player.name}
            </span>
          </button>
        );
      })}
    </div>
  );
}
