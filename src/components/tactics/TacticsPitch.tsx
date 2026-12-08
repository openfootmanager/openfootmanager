import { useId, useRef, useState, type JSX } from "react";
import { Star } from "lucide-react";
import { useTranslation } from "react-i18next";

import { getPlayerOvr } from "../../lib/helpers";
import type { FamiliarityTable } from "../../hooks/useFamiliarity";
import type { PositionTable } from "../../lib/positionTable";
import { usePositionTable } from "../../hooks/usePositionGroups";
import type { PlayerData, TeamMatchRolesData } from "../../store/gameStore";
import type { PitchSpot } from "../../store/generated/PitchSpot";
import type { SlotPlacement } from "../../store/generated/SlotPlacement";
import { Badge, Button, Card, PitchToken, pitchTokenSummary, type PitchFitTone } from "../ui";
import {
  getSquadTacticalFit,
  translatePositionAbbreviation,
  translatePositionLabel,
} from "../squad/SquadTab.helpers";
import type { TacticsPitchSlot } from "./TacticsTab.helpers";
import type { TacticsPhaseSettings } from "../../store/types";
import { MATCH_ROLE_LABEL_KEYS } from "./TacticsRoles.helpers";
import { tokenPlaceStyle } from "./TacticsPitch.helpers";
import TacticsPitchMarkings from "./TacticsPitchMarkings";
import { usePitchPlacement, type PlacementStep } from "./usePitchPlacement";

interface TacticsPitchProps {
  /** The screen's one familiarity table, the one its count and its writers grade with. */
  familiarity: FamiliarityTable;
  /** The table, the familiarity and the squad's answer are all in: tokens state a fit only then. */
  lineupReady: boolean;
  formation: string;
  matchRoles?: TeamMatchRolesData;
  tacticsPhase?: TacticsPhaseSettings;
  /** The player picked in the table, marked here so the two views agree. */
  selectedPlayerId: string | null;
  /** The second pick, marked the same way. */
  comparePlayerId: string | null;
  /** Null until the lineup can be graded: the badge then claims no count. */
  outOfPositionCount: number | null;
  pitchSlots: TacticsPitchSlot[];
  /** What each placed slot does in a match, by slot index, as the backend's lineup lists it. */
  placements?: ReadonlyArray<SlotPlacement | null> | null;
  /**
   * Stands a slot at a spot on the pitch, or back where the formation draws it (`null`). Resolves
   * false when it was not saved.
   */
  onPlaceSlot: (slotIndex: number, spot: PitchSpot | null) => Promise<boolean>;
}

/** What the screen says when a slot is lifted, dropped or put back. */
const ANNOUNCEMENT_KEYS = {
  lifted: "tactics.placement.lifted",
  dropped: "tactics.placement.dropped",
  putBack: "tactics.placement.putBack",
} as const satisfies Record<PlacementStep, string>;

/** The goalkeeper stands in goal: his token is drawn, never offered as a control to move. */
function canBePlaced(slot: TacticsPitchSlot): boolean {
  return slot.position !== "Goalkeeper";
}

/** A share of a line's work as the whole percent the list shows. */
function asPercent(share: number): number {
  return Math.round(share * 100);
}

interface RoleMarker {
  key: keyof TeamMatchRolesData;
  shortLabel: string;
  toneClassName: string;
}

function getFitTone(
  player: PlayerData | null,
  slotPosition: string,
  positionTable: PositionTable,
  familiarity: FamiliarityTable,
  lineupReady: boolean,
): PitchFitTone {
  // The tone waits on what the count waits on, so the pitch never states a verdict in one place
  // and withholds it in another.
  if (!player || !lineupReady) {
    return "empty";
  }

  // No grade (not loaded, or not the club's) is no verdict: the token says nothing of fit.
  switch (getSquadTacticalFit(player, slotPosition, positionTable, familiarity)) {
    case "natural":
      return "exact";
    case "out":
      return "out";
    case "adapted":
      return "adapted";
    default:
      return "empty";
  }
}

function getRoleMarkers(
  matchRoles: TeamMatchRolesData | undefined,
  playerId: string,
): RoleMarker[] {
  if (!matchRoles) {
    return [];
  }

  const markers: RoleMarker[] = [];

  if (matchRoles.captain === playerId) {
    markers.push({
      key: "captain",
      shortLabel: "C",
      toneClassName: "border-accent-500 bg-accent-500 text-white",
    });
  }

  if (matchRoles.vice_captain === playerId) {
    markers.push({
      key: "vice_captain",
      shortLabel: "VC",
      toneClassName: "border-white/60 bg-gray-800/85 text-white",
    });
  }

  if (matchRoles.penalty_taker === playerId) {
    markers.push({
      key: "penalty_taker",
      shortLabel: "PK",
      toneClassName: "border-primary-500 bg-primary-500 text-white",
    });
  }

  if (matchRoles.free_kick_taker === playerId) {
    markers.push({
      key: "free_kick_taker",
      shortLabel: "FK",
      toneClassName: "border-success-600 bg-success-600 text-white",
    });
  }

  if (matchRoles.corner_taker === playerId) {
    markers.push({
      key: "corner_taker",
      shortLabel: "CK",
      toneClassName: "border-orange-500 bg-orange-500 text-white",
    });
  }

  return markers;
}

/**
 * How far a token reaches from the point it is drawn at: half its width with its focus ring, and
 * half its height with the badges that stand above it.
 */
const TOKEN_REACH = { x: "3.25rem", y: "3rem" };

/** A token that can be dragged or carried: grabbable, and never scrolled or selected instead. */
const MOVABLE_TOKEN_CLASS_NAME =
  "cursor-grab touch-none select-none active:cursor-grabbing aria-pressed:z-30 aria-pressed:ring-2 aria-pressed:ring-focus focus:outline-none focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page";

function getPitchMarkerClassName(isSelected: boolean, isComparing: boolean): string {
  const base =
    "absolute z-20 flex w-[6rem] -translate-x-1/2 -translate-y-1/2 flex-col items-center gap-0.5 rounded-2xl px-1 py-1 text-center";

  if (isSelected) {
    return `${base} bg-accent-500/15 ring-2 ring-accent-300/60 shadow-lg`;
  }

  if (isComparing) {
    return `${base} bg-primary-500/10 ring-2 ring-primary-300/50 shadow-lg`;
  }

  return base;
}

function getSlotTargetClassName(hasPlayer: boolean): string {
  if (hasPlayer) {
    return "absolute z-10 h-[4.5rem] w-[4.5rem] -translate-x-1/2 -translate-y-1/2 rounded-full border border-white/10 bg-transparent";
  }

  return "absolute z-10 h-[4.5rem] w-[4.5rem] -translate-x-1/2 -translate-y-1/2 rounded-full border border-dashed border-white/25 bg-black/10";
}

function getPitchDisplayName(player: PlayerData): string {
  return (player.match_name || player.full_name).toUpperCase();
}

export default function TacticsPitch({
  familiarity,
  lineupReady,
  formation,
  matchRoles,
  tacticsPhase,
  selectedPlayerId,
  comparePlayerId,
  outOfPositionCount,
  pitchSlots,
  placements,
  onPlaceSlot,
}: TacticsPitchProps): JSX.Element {
  const { t } = useTranslation();
  const positionTable = usePositionTable();
  const title = `${t("preMatch.startingXI")} - ${formation}`;
  const drawing = useRef<HTMLDivElement>(null);
  const [announcement, setAnnouncement] = useState("");
  const placement = usePitchPlacement({
    drawing,
    onPlaceSlot,
    announce: (step, slot) => {
      if (!slot.player) return;
      setAnnouncement(t(ANNOUNCEMENT_KEYS[step], { name: getPitchDisplayName(slot.player) }));
    },
  });

  // What the drawing says about one slot, in words: the position, the player and, once the lineup
  // can be graded, how he fits it; then the match roles he holds (the drawing's C, VC, PK, FK, CK).
  // An empty slot says so.
  function describeSlot(slot: TacticsPitchSlot): { text: string; roles: string[] } {
    const position = translatePositionLabel(t, slot.position);
    if (!slot.player) return { text: t("tactics.emptySlot", { position }), roles: [] };

    const fitTone = getFitTone(slot.player, slot.position, positionTable, familiarity, lineupReady);
    const summary = pitchTokenSummary(t, slot.player.condition, fitTone);

    return {
      text: t("tactics.slotSummary", {
        position,
        player: getPitchDisplayName(slot.player),
        summary,
      }),
      roles: getRoleMarkers(matchRoles, slot.player.id).map((marker) =>
        t(MATCH_ROLE_LABEL_KEYS[marker.key]),
      ),
    };
  }

  return (
    <Card className="overflow-hidden">
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-t-xl border-b border-gray-100 bg-linear-to-r from-navy-700 to-navy-800 px-5 py-4 dark:border-navy-600">
        <h3 className="flex items-center gap-2 text-sm font-heading font-bold uppercase tracking-wide text-white">
          <Star className="h-4 w-4 fill-current text-accent-400" />
          {title}
        </h3>
        <div className="flex flex-wrap items-center justify-end gap-2">
          {outOfPositionCount === null ? null : (
            <Badge variant={outOfPositionCount > 0 ? "danger" : "success"} size="sm">
              {outOfPositionCount} {t("squad.outOfPosition")}
            </Badge>
          )}
          <span className="rounded-full bg-success-500/15 px-2.5 py-1 text-[10px] font-heading font-bold uppercase tracking-widest text-success-300">
            {t("tactics.naturalFit")}
          </span>
          <span className="rounded-full bg-accent-500/15 px-2.5 py-1 text-[10px] font-heading font-bold uppercase tracking-widest text-accent-300">
            {t("tactics.adaptedFit")}
          </span>
          <span className="rounded-full bg-red-500/15 px-2.5 py-1 text-[10px] font-heading font-bold uppercase tracking-widest text-red-300">
            {t("squad.outOfPosition")}
          </span>
        </div>
      </div>

      <div className="p-5 sm:p-6 lg:p-7">
        <p className="mb-3 text-caption text-fg-muted">{t("tactics.placement.hint")}</p>
        {/* A live region, not a second status: the tab's one status is its lineup-loading notice. */}
        <p aria-live="polite" className="sr-only">
          {announcement}
        </p>
        {/* Who stands where, in words, for a screen reader: the drawing below adds only the
            controls that move an outfield player, and hides its pictures from them. */}
        <ul aria-label={title} className="sr-only">
          {pitchSlots.map((slot) => {
            const { text, roles } = describeSlot(slot);
            return (
              <li key={slot.index}>
                {text}
                {roles.map((role) => (
                  <span key={role}> {role}</span>
                ))}
              </li>
            );
          })}
        </ul>
        <div
          ref={drawing}
          role="group"
          aria-label={t("tactics.pitch")}
          className="relative mx-auto w-full max-w-[36rem] overflow-hidden rounded-[1.5rem] border border-primary-500/20 bg-linear-to-b from-primary-500 to-primary-700 shadow-inner"
        >
          <div className="aspect-[8/10] min-h-[35rem] w-full">
            <TacticsPitchMarkings tacticsPhase={tacticsPhase} />

            {pitchSlots.map((slot) => {
              const player = slot.player;
              const fitTone = getFitTone(
                player,
                slot.position,
                positionTable,
                familiarity,
                lineupReady,
              );
              const point = placement.pointOf(slot);
              const markerClassName = player
                ? getPitchMarkerClassName(
                    selectedPlayerId === player.id,
                    comparePlayerId === player.id,
                  )
                : "";
              const token = player ? (
                <PitchToken
                  name={getPitchDisplayName(player)}
                  positionAbbr={translatePositionAbbreviation(t, slot.position)}
                  position={slot.position}
                  ovr={getPlayerOvr(player)}
                  condition={player.condition}
                  fitTone={fitTone}
                  hidePortrait
                  markers={getRoleMarkers(matchRoles, player.id)}
                />
              ) : null;

              return (
                <div
                  key={slot.index}
                  className="absolute"
                  style={tokenPlaceStyle(point, TOKEN_REACH)}
                >
                  <div
                    aria-hidden="true"
                    data-testid={`pitch-slot-${slot.index}`}
                    className={getSlotTargetClassName(!!player)}
                  />

                  {player && canBePlaced(slot) ? (
                    <button
                      type="button"
                      data-testid={`pitch-player-${player.id}`}
                      aria-label={t("tactics.placement.move", {
                        name: getPitchDisplayName(player),
                        position: translatePositionLabel(t, slot.position),
                      })}
                      className={`${markerClassName} ${MOVABLE_TOKEN_CLASS_NAME}`}
                      {...placement.tokenProps(slot)}
                    >
                      {token}
                    </button>
                  ) : player ? (
                    <div
                      aria-hidden="true"
                      data-testid={`pitch-player-${player.id}`}
                      className={markerClassName}
                    >
                      {token}
                    </div>
                  ) : (
                    <div
                      aria-hidden="true"
                      className="absolute z-20 flex w-[4.5rem] -translate-x-1/2 -translate-y-1/2 flex-col items-center text-center"
                    >
                      <div className="flex h-11 w-11 items-center justify-center rounded-full border border-dashed border-white/28 bg-black/12 text-[10px] font-heading font-bold uppercase tracking-[0.18em] text-white/70">
                        {translatePositionAbbreviation(t, slot.position)}
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
        <PlacedPlayers
          pitchSlots={pitchSlots}
          placements={placements}
          onReset={(slotIndex) => void onPlaceSlot(slotIndex, null)}
        />
      </div>
    </Card>
  );
}

/**
 * The players the manager stood somewhere of his own, each with what the backend says he does in a
 * match from there and a button that puts him back where the formation draws him. Nothing while
 * nobody is placed.
 */
function PlacedPlayers({
  pitchSlots,
  placements,
  onReset,
}: {
  pitchSlots: TacticsPitchSlot[];
  placements: TacticsPitchProps["placements"];
  onReset: (slotIndex: number) => void;
}): JSX.Element | null {
  const { t } = useTranslation();
  const headingId = useId();
  const placed = pitchSlots.filter((slot) => slot.spot !== null && slot.player !== null);
  if (placed.length === 0) return null;

  return (
    <section aria-labelledby={headingId} className="mt-4">
      <h4
        id={headingId}
        className="text-body font-heading font-bold uppercase tracking-label text-fg"
      >
        {t("tactics.placement.placedHeading")}
      </h4>
      <ul className="mt-2 flex flex-col gap-2">
        {placed.map((slot) => {
          const name = slot.player ? getPitchDisplayName(slot.player) : "";
          // The lineup answers a moment after the save: its shares are shown only once they are
          // the ones for the spot the slot stands at now.
          const answer = placements?.[slot.index] ?? null;
          const shares =
            answer &&
            answer.spot.depth === slot.spot?.depth &&
            answer.spot.lateral === slot.spot?.lateral
              ? answer
              : null;
          return (
            <li
              key={slot.index}
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-sunken px-3 py-2"
            >
              <span className="text-body font-medium text-fg">{name}</span>
              {shares ? (
                <span className="text-caption text-fg-muted">
                  {t("tactics.placement.shares", {
                    defence: asPercent(shares.defence),
                    midfield: asPercent(shares.midfield),
                    attack: asPercent(shares.attack),
                  })}
                </span>
              ) : null}
              <Button
                variant="outline"
                size="sm"
                aria-label={t("tactics.placement.resetLabel", { name })}
                onClick={() => onReset(slot.index)}
              >
                {t("tactics.placement.reset")}
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
