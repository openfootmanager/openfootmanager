// The two tables of the substitutions screen: the eleven on the pitch and the bench.
//
// Rows are buttons in a group, not table rows with a button role: each is one control with one
// accessible name that says everything the row shows (who, where, how fit, how rated, any card or
// knock), the grid only lines the cells up. Each table is one tab stop and the arrows move between
// its rows. Every figure's band and tone is the backend's; nothing here compares a number.
import { useMemo, useRef, type KeyboardEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { usePositionTable } from "../../../hooks/usePositionGroups";
import { useRatingTiers } from "../../../hooks/useRatingTiers";
import type { ConditionStatus } from "../../../store/types";
import { resolveBackendText } from "../../../utils/backendI18n";
import {
  buildPitchRows,
  translatePositionAbbreviation,
  translatePositionLabel,
} from "../../squad/SquadTab.helpers";
import { Badge, ConditionMeter, PositionBadge, RatingChip } from "../../ui";
import { rovingTarget } from "../../ui/roving";
import { sortByPositionGroup } from "../sortByPositionGroup";
import type { EnginePlayerData } from "../types";

const XI_COLUMNS = "grid-cols-[1.75rem_2.5rem_minmax(0,1fr)_3.25rem_8rem_2.5rem]";
const BENCH_COLUMNS = "grid-cols-[1.75rem_2.5rem_minmax(0,1fr)_8rem_2.5rem]";

const ROW_CLASS =
  "grid h-row w-full items-center gap-2 border-b border-line px-3 text-left text-body text-fg transition-colors hover:bg-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus disabled:cursor-not-allowed disabled:opacity-60 aria-pressed:bg-selected-tint aria-pressed:ring-2 aria-pressed:ring-inset aria-pressed:ring-selected";

/** One tab stop for a list of row buttons, and the up and down arrows between them. */
function useRovingRows(count: number, activeIndex: number) {
  const rows = useRef<(HTMLButtonElement | null)[]>([]);
  return {
    ref: (index: number) => (element: HTMLButtonElement | null) => {
      rows.current[index] = element;
    },
    tabIndex: (index: number) => (index === activeIndex ? 0 : -1),
    onKeyDown: (index: number) => (event: KeyboardEvent) => {
      const next = rovingTarget(event.key, index, count, { upDown: true, wrap: false });
      if (next !== null) {
        event.preventDefault();
        rows.current[next]?.focus();
      }
    },
  };
}

function Header({ columns, labels }: { columns: string; labels: string[] }) {
  return (
    <div
      aria-hidden="true"
      className={`grid h-9 items-center gap-2 border-b border-line bg-sunken px-3 text-caption text-fg-subtle ${columns}`}
    >
      {labels.map((label, index) => (
        <span key={`${label}-${index}`}>{label}</span>
      ))}
    </div>
  );
}

function Flags({ booked, knockMinute }: { booked: boolean; knockMinute: number | undefined }) {
  return (
    <span className="flex items-center gap-1">
      {booked ? <span className="h-3.5 w-2.5 rounded-xs bg-warning-solid" /> : null}
      {knockMinute === undefined ? null : (
        <span className="rounded-md bg-warning-tint px-1 text-caption font-bold text-warning">
          K
        </span>
      )}
    </span>
  );
}

/** What a row says to a screen reader: the same facts the cells show, in one sentence. */
function useRowName() {
  const { t } = useTranslation();
  return (parts: {
    number: number | null | undefined;
    name: string;
    position: string;
    status: ConditionStatus | undefined;
    condition: number;
    ovr: number;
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
    <section className="flex min-h-0 flex-col overflow-hidden rounded-xl border border-line bg-panel">
      <header className="flex h-10 shrink-0 items-center justify-between gap-2 border-b border-line px-3">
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
  conditionOf: (playerId: string) => ConditionStatus | undefined;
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
  conditionOf,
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
  const roving = useRovingRows(players.length, selectedIndex >= 0 ? selectedIndex : 0);

  return (
    <TableCard title={t("substitutions.onThePitch")} hint={t("substitutions.pressPlayerHint")}>
      <Header
        columns={XI_COLUMNS}
        labels={[
          "#",
          t("common.position"),
          t("common.player"),
          t("substitutions.flagsColumn"),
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
          const slot = slotPositions[index] ?? player.position;
          const abbreviation = translatePositionAbbreviation(t, slot);
          const replacement = comingOn[player.id];
          const booked = (yellows[player.id] ?? 0) > 0;
          const knockMinute = knocks[player.id];
          const isSentOff = sentOff.includes(player.id);
          return (
            <button
              key={player.id}
              ref={roving.ref(index)}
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
                extra: [
                  booked && t("match.eventTypes.YellowCard"),
                  knockMinute !== undefined && t("substitutions.knockAt", { minute: knockMinute }),
                  isSentOff && t("match.eventTypes.RedCard"),
                  replacement && t("substitutions.replacedBy", { name: replacement.name }),
                ],
              })}
              className={`${ROW_CLASS} ${XI_COLUMNS}`}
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
                {replacement ? (
                  <Badge
                    variant="primary"
                    size="sm"
                  >{`→ #${replacement.number ?? replacement.name}`}</Badge>
                ) : null}
                {isSentOff ? (
                  <Badge variant="danger" size="sm">
                    {t("match.eventTypes.RedCard")}
                  </Badge>
                ) : null}
              </span>
              <span aria-hidden="true">
                <Flags booked={booked} knockMinute={knockMinute} />
              </span>
              <span aria-hidden="true">
                <ConditionMeter value={player.condition} status={status} />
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
  const roving = useRovingRows(players.length, 0);
  const positionTable = usePositionTable();
  // The one ordering of every match-day list, so the replacement for a position is found where the
  // eye expects it (#371).
  const ordered = sortByPositionGroup(players, positionTable);

  return (
    <TableCard
      title={`${t("match.bench")} · ${players.length}`}
      hint={canChoose ? undefined : (blockedReason ?? t("substitutions.chooseWhoComesOff"))}
    >
      <Header
        columns={BENCH_COLUMNS}
        labels={[
          "#",
          t("common.position"),
          t("common.player"),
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
              onMouseEnter={() => onPreview?.(player.id)}
              onMouseLeave={() => onPreview?.(null)}
              onFocus={() => onPreview?.(player.id)}
              onBlur={() => onPreview?.(null)}
              onKeyDown={roving.onKeyDown(index)}
              aria-label={rowName({
                number,
                name: player.name,
                position: abbreviation,
                status,
                condition: player.condition,
                ovr: player.ovr,
                extra: [
                  isStaged && t("substitutions.staged"),
                  isOff && t("substitutions.alreadyOff"),
                ],
              })}
              className={`${ROW_CLASS} ${BENCH_COLUMNS}`}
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
                  <Badge variant="primary" size="sm">
                    {t("substitutions.staged")}
                  </Badge>
                ) : null}
                {isOff ? (
                  <Badge variant="neutral" size="sm">
                    {t("substitutions.alreadyOff")}
                  </Badge>
                ) : null}
              </span>
              <span aria-hidden="true">
                <ConditionMeter value={player.condition} status={status} />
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
