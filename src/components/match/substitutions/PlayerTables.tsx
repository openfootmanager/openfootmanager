// The two tables of the substitutions screen: the eleven on the pitch and the bench.
//
// Rows are buttons in a group, not table rows with a button role: each is one control with one
// accessible name that says everything the row shows (who, where, how fit, how rated, any card or
// knock), the grid only lines the cells up. Each table is one tab stop and the arrows move between
// its rows. Every figure's band and tone is the backend's; nothing here compares a number.
import { CONTRAST_BOOKING, CONTRAST_ROW_EDGE } from "../../ui/contrast";
import { Activity, LogOut } from "lucide-react";
import { useMemo, useRef, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useMoraleFact } from "./useMoraleFact";
import { usePositionTable } from "../../../hooks/usePositionGroups";
import { useRatingTiers } from "../../../hooks/useRatingTiers";
import type { ConditionStatus } from "../../../store/types";
import { resolveBackendText } from "../../../utils/backendI18n";
import {
  buildPitchRows,
  translatePositionAbbreviation,
  translatePositionLabel,
} from "../../squad/SquadTab.helpers";
import { MoraleValue, Badge, ConditionMeter, PositionBadge, RatingChip } from "../../ui";
import { rovingTarget } from "../../ui/roving";
import { sortByPositionGroup } from "../sortByPositionGroup";
import type { EnginePlayerData } from "../types";
import { INSET_FOCUS_RING } from "../../ui/focusRing";

// One set of columns for both tables: number, line, name (with its card and knock marks), morale,
// condition, overall. Each table is its own container and its columns follow its own width, in
// rem so they follow the interface scale: the name keeps the room the figures leave, and the
// figures give way in order (the condition bar, then the morale) before the name does. A viewport
// width cannot say this, since the same window is 60rem at one scale and 48rem at another.
const ROW_COLUMNS =
  "grid-cols-[1.5rem_2.25rem_minmax(0,1fr)_5.5rem_2.25rem] @[24rem]:grid-cols-[1.5rem_2.25rem_minmax(0,1fr)_2.5rem_5.5rem_2.25rem] @[27rem]:grid-cols-[1.5rem_2.25rem_minmax(0,1fr)_2.5rem_8rem_2.25rem]";
const METER_BAR = "w-11 @max-[27rem]:hidden";
const MORALE_CELL = "hidden text-caption text-right @[24rem]:block";
const STAGED_CHIP = "shrink-0 whitespace-nowrap @max-[25rem]:hidden";

const ROW_CLASS = `grid h-row w-full items-center gap-2 border-b border-line px-3 text-left text-body text-fg transition-colors hover:bg-hover ${INSET_FOCUS_RING} disabled:cursor-not-allowed disabled:opacity-60 aria-pressed:bg-selected-tint aria-pressed:ring-2 aria-pressed:ring-inset aria-pressed:ring-selected`;

/**
 * One tab stop for a list of row buttons, and the up and down arrows between them. A row that
 * cannot be pressed is never the stop and is stepped over: focus cannot rest on a disabled button,
 * so a stop on one would leave the table with none and the arrows stuck behind it.
 */
function useRovingRows(disabled: readonly boolean[], preferredIndex: number) {
  const rows = useRef<(HTMLButtonElement | null)[]>([]);
  const count = disabled.length;
  const firstEnabled = disabled.findIndex((isDisabled) => !isDisabled);
  const activeIndex =
    preferredIndex >= 0 && preferredIndex < count && !disabled[preferredIndex]
      ? preferredIndex
      : firstEnabled;

  // The nearest row that can be pressed, looking from `from` in direction `step`.
  const enabledFrom = (from: number, step: 1 | -1): number | null => {
    for (let index = from; index >= 0 && index < count; index += step) {
      if (!disabled[index]) return index;
    }
    return null;
  };

  return {
    ref: (index: number) => (element: HTMLButtonElement | null) => {
      rows.current[index] = element;
    },
    tabIndex: (index: number) => (index === activeIndex ? 0 : -1),
    onKeyDown: (index: number) => (event: KeyboardEvent) => {
      const raw = rovingTarget(event.key, index, count, { upDown: true, wrap: false });
      if (raw === null) return;
      event.preventDefault();
      let target: number | null;
      if (event.key === "Home") target = enabledFrom(0, 1);
      else if (event.key === "End") target = enabledFrom(count - 1, -1);
      else target = raw === index ? null : enabledFrom(raw, raw > index ? 1 : -1);
      if (target !== null) rows.current[target]?.focus();
    },
  };
}

const HEADER_LABELS = [
  { id: "number" },
  { id: "line" },
  { id: "player" },
  { id: "morale", className: MORALE_CELL },
  { id: "condition" },
  { id: "overall" },
] as const;

function Header({ columns, labels }: { columns: string; labels: string[] }) {
  return (
    <div
      aria-hidden="true"
      className={`grid h-row items-center gap-2 border-b border-line bg-sunken px-3 text-caption text-fg-subtle ${columns}`}
    >
      {HEADER_LABELS.map((column, index) => (
        <span key={column.id} className={"className" in column ? column.className : undefined}>
          {labels[index]}
        </span>
      ))}
    </div>
  );
}

/** A card and a knock beside a name: marks only; the row's name says them in words. */
function Flags({ booked, knockMinute }: { booked: boolean; knockMinute: number | undefined }) {
  return (
    <>
      {booked ? (
        <span
          aria-hidden="true"
          className={`h-3.5 w-2.5 shrink-0 rounded-xs bg-warning-solid ${CONTRAST_BOOKING}`}
        />
      ) : null}
      {knockMinute === undefined ? null : (
        <Activity aria-hidden="true" className="size-3.5 shrink-0 text-warning" />
      )}
    </>
  );
}

/** What a row says to a screen reader: the same facts the cells show, in one sentence. */
function useRowName() {
  const moraleFact = useMoraleFact();
  const { t } = useTranslation();
  return (parts: {
    number: number | null | undefined;
    name: string;
    position: string;
    status: ConditionStatus | undefined;
    condition: number;
    ovr: number;
    morale: number | undefined;
    extra: (string | false | null | undefined)[];
  }) =>
    [
      parts.number == null ? "" : `#${parts.number}`,
      parts.name,
      parts.position,
      [
        parts.status ? resolveBackendText(parts.status.label_key, "") : "",
        String(Math.round(parts.condition)),
      ]
        .filter((part) => part !== "")
        .join(" "),
      t("common.overallRating", { value: Math.round(parts.ovr) }),
      moraleFact(parts.morale)?.text,
      ...parts.extra,
    ]
      .filter((part) => part !== "" && part !== false && part != null)
      .join(", ");
}

function TableCard({
  title,
  hint,
  children,
}: {
  title: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <section className="@container flex min-h-0 flex-col overflow-hidden rounded-xl border border-line bg-panel">
      <header className="flex h-panel-header shrink-0 items-center justify-between gap-2 border-b border-line px-3">
        <h3 className="font-heading text-lead font-semibold uppercase tracking-label">{title}</h3>
        {hint ? <span className="truncate text-caption text-fg-subtle">{hint}</span> : null}
      </header>
      {children}
    </section>
  );
}

export interface XiTableProps {
  formation: string;
  /** The eleven, in the engine's slot order. */
  players: EnginePlayerData[];
  sentOff: string[];
  /** Off the pitch injured: unlike a player sent off, one of them can still be replaced. */
  injuredOff: string[];
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  moraleOf: (playerId: string) => number | undefined;
  yellows: Record<string, number>;
  knocks: Record<string, number>;
  numberOf: (playerId: string) => number | null | undefined;
  /** The bench player each starter lined up to come off is replaced by, by the starter's id. */
  comingOn: Record<string, { name: string; number: number | null | undefined }>;
  selectedId: string | null;
  onSelect: (playerId: string) => void;
}

export function XiTable({
  formation,
  players,
  sentOff,
  injuredOff,
  conditionOf,
  moraleOf,
  yellows,
  knocks,
  numberOf,
  comingOn,
  selectedId,
  onSelect,
}: XiTableProps) {
  const { t } = useTranslation();
  const tierOf = useRatingTiers();
  const rowName = useRowName();
  const slotPositions = useMemo(
    () => buildPitchRows(formation).flatMap((row) => row.positions),
    [formation],
  );
  const selectedIndex = players.findIndex((player) => player.id === selectedId);
  const roving = useRovingRows(
    players.map((player) => sentOff.includes(player.id)),
    selectedIndex,
  );

  return (
    <TableCard title={t("substitutions.onThePitch")} hint={t("substitutions.pressPlayerHint")}>
      <Header
        columns={ROW_COLUMNS}
        labels={[
          "#",
          "",
          t("common.player"),
          t("substitutions.moraleColumn"),
          t("common.condition"),
          t("common.ovr"),
        ]}
      />
      <div
        role="group"
        aria-label={t("substitutions.onThePitch")}
        className="min-h-0 flex-1 overflow-y-auto"
      >
        {players.map((player, index) => {
          const status = conditionOf(player.id);
          const number = numberOf(player.id);
          // A reserve goalkeeper who came on for an outfielder keeps the engine's Goalkeeper
          // position in that outfielder's slot: the slot's label would name him a striker.
          const slot =
            player.position === "Goalkeeper"
              ? player.position
              : (slotPositions[index] ?? player.position);
          const abbreviation = translatePositionAbbreviation(t, slot);
          const replacement = comingOn[player.id];
          const booked = (yellows[player.id] ?? 0) > 0;
          const isInjuredOff = injuredOff.includes(player.id);
          // The injury that took him off is the knock: it is told once.
          const knockMinute = isInjuredOff ? undefined : knocks[player.id];
          const isSentOff = sentOff.includes(player.id);
          return (
            <button
              key={player.id}
              ref={roving.ref(index)}
              data-xi-row={player.id}
              type="button"
              disabled={isSentOff}
              aria-pressed={player.id === selectedId}
              tabIndex={roving.tabIndex(index)}
              onClick={() => onSelect(player.id)}
              onKeyDown={roving.onKeyDown(index)}
              aria-label={rowName({
                number,
                name: player.name,
                position: abbreviation,
                status,
                condition: player.condition,
                ovr: player.ovr,
                morale: moraleOf(player.id),
                extra: [
                  booked && t("match.eventTypes.YellowCard"),
                  knockMinute !== undefined && t("substitutions.knockAt", { minute: knockMinute }),
                  isSentOff && t("match.eventTypes.RedCard"),
                  isInjuredOff && t("match.eventTypes.Injury"),
                  replacement && t("substitutions.replacedBy", { name: replacement.name }),
                ],
              })}
              className={`${ROW_CLASS} ${ROW_COLUMNS} ${player.id === selectedId ? CONTRAST_ROW_EDGE : ""}`}
            >
              <span aria-hidden="true" className="text-caption tabular-nums text-fg-subtle">
                {number ?? ""}
              </span>
              <span aria-hidden="true">
                <PositionBadge
                  position={slot}
                  label={abbreviation}
                  name={translatePositionLabel(t, slot)}
                />
              </span>
              <span aria-hidden="true" className="flex min-w-0 items-center gap-2 font-semibold">
                <span className="truncate">{player.name}</span>
                <Flags booked={booked} knockMinute={knockMinute} />
                {replacement ? (
                  <Badge variant="primary" size="sm" className="shrink-0 whitespace-nowrap">
                    {replacement.number == null
                      ? `→ ${replacement.name}`
                      : `→ #${replacement.number}`}
                  </Badge>
                ) : null}
                {isSentOff ? (
                  <Badge variant="danger" size="sm">
                    {t("match.eventTypes.RedCard")}
                  </Badge>
                ) : null}
                {isInjuredOff ? (
                  <Badge variant="danger" size="sm">
                    {t("match.eventTypes.Injury")}
                  </Badge>
                ) : null}
              </span>
              <span aria-hidden="true" className={MORALE_CELL}>
                <MoraleValue value={moraleOf(player.id)} />
              </span>
              <span aria-hidden="true">
                <ConditionMeter value={player.condition} status={status} barClassName={METER_BAR} />
              </span>
              <span aria-hidden="true">
                <RatingChip value={player.ovr} tier={tierOf(player.ovr)} />
              </span>
            </button>
          );
        })}
      </div>
    </TableCard>
  );
}

export interface BenchTableProps {
  players: EnginePlayerData[];
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  moraleOf: (playerId: string) => number | undefined;
  numberOf: (playerId: string) => number | null | undefined;
  /** The bench players already lined up to come on. */
  stagedOnIds: ReadonlySet<string>;
  /** The players already substituted off: they sit on the bench and cannot come back. */
  substitutedOffIds: ReadonlySet<string>;
  /** Whether a starter is chosen to come off, so a bench row can be pressed. */
  canChoose: boolean;
  /** Why no row can be pressed, when it is not for want of a chosen starter. */
  blockedReason?: string;
  onChoose: (playerId: string) => void;
  /** The row under the pointer or the focus, or null when it is left: for a preview of the swap. */
  onPreview?: (playerId: string | null) => void;
}

export function BenchTable({
  players,
  conditionOf,
  moraleOf,
  numberOf,
  stagedOnIds,
  substitutedOffIds,
  canChoose,
  blockedReason,
  onChoose,
  onPreview,
}: BenchTableProps) {
  const { t } = useTranslation();
  const tierOf = useRatingTiers();
  const rowName = useRowName();
  const positionTable = usePositionTable();
  // The one ordering of every match-day list, so the replacement for a position is found where the
  // eye expects it (#371).
  const ordered = sortByPositionGroup(players, positionTable);
  // The pointer and the focus each own a preview, and the one that moved last is shown: with the
  // pointer resting on one row, the arrows move the focus to another, and Enter stages that one.
  // Leaving one input shows what the other still holds (a focused row the pointer has passed over
  // keeps its preview).
  const previewInputs = useRef<{
    pointer: string | null;
    focus: string | null;
    latest: "pointer" | "focus";
  }>({ pointer: null, focus: null, latest: "pointer" });
  const previewFrom = (input: "pointer" | "focus", playerId: string | null) => {
    const inputs = previewInputs.current;
    inputs[input] = playerId;
    if (playerId !== null) inputs.latest = input;
    const other = input === "pointer" ? "focus" : "pointer";
    onPreview?.(inputs[inputs.latest] ?? inputs[other]);
  };
  const roving = useRovingRows(
    ordered.map((player) => !canChoose || substitutedOffIds.has(player.id)),
    0,
  );

  return (
    <TableCard
      title={`${t("match.bench")} · ${players.length}`}
      hint={canChoose ? undefined : (blockedReason ?? t("substitutions.chooseWhoComesOff"))}
    >
      <Header
        columns={ROW_COLUMNS}
        labels={[
          "#",
          "",
          t("common.player"),
          t("substitutions.moraleColumn"),
          t("common.condition"),
          t("common.ovr"),
        ]}
      />
      <div role="group" aria-label={t("match.bench")} className="min-h-0 flex-1 overflow-y-auto">
        {ordered.map((player, index) => {
          const status = conditionOf(player.id);
          const number = numberOf(player.id);
          const abbreviation = translatePositionAbbreviation(t, player.position);
          const isOff = substitutedOffIds.has(player.id);
          const isStaged = stagedOnIds.has(player.id);
          return (
            <button
              key={player.id}
              ref={roving.ref(index)}
              type="button"
              disabled={!canChoose || isOff}
              aria-pressed={isStaged}
              tabIndex={roving.tabIndex(index)}
              onClick={() => onChoose(player.id)}
              onMouseEnter={() => previewFrom("pointer", player.id)}
              onMouseLeave={() => previewFrom("pointer", null)}
              onFocus={() => previewFrom("focus", player.id)}
              onBlur={() => previewFrom("focus", null)}
              onKeyDown={roving.onKeyDown(index)}
              aria-label={rowName({
                number,
                name: player.name,
                position: abbreviation,
                status,
                condition: player.condition,
                ovr: player.ovr,
                morale: moraleOf(player.id),
                extra: [
                  isStaged && t("substitutions.staged"),
                  isOff && t("substitutions.alreadyOff"),
                ],
              })}
              className={`${ROW_CLASS} ${ROW_COLUMNS} ${isStaged ? CONTRAST_ROW_EDGE : ""}`}
            >
              <span aria-hidden="true" className="text-caption tabular-nums text-fg-subtle">
                {number ?? ""}
              </span>
              <span aria-hidden="true">
                <PositionBadge
                  position={player.position}
                  label={abbreviation}
                  name={translatePositionLabel(t, player.position)}
                />
              </span>
              <span aria-hidden="true" className="flex min-w-0 items-center gap-2 font-semibold">
                <span className="truncate">{player.name}</span>
                {isStaged ? (
                  // Where the row is narrow the name matters more: the row's highlight and its
                  // accessible name already say it is staged.
                  <Badge variant="primary" size="sm" className={STAGED_CHIP}>
                    {t("substitutions.staged")}
                  </Badge>
                ) : null}
                {isOff ? (
                  // An icon, not a chip: the name needs the room, and the row's name says it.
                  <span title={t("substitutions.alreadyOff")} className="shrink-0">
                    <LogOut aria-hidden="true" className="size-4 text-fg-subtle" />
                  </span>
                ) : null}
              </span>
              <span aria-hidden="true" className={MORALE_CELL}>
                <MoraleValue value={moraleOf(player.id)} />
              </span>
              <span aria-hidden="true">
                <ConditionMeter value={player.condition} status={status} barClassName={METER_BAR} />
              </span>
              <span aria-hidden="true">
                <RatingChip value={player.ovr} tier={tierOf(player.ovr)} />
              </span>
            </button>
          );
        })}
      </div>
    </TableCard>
  );
}
