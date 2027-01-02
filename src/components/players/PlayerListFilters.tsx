import { choiceContrast } from "../ui/contrast";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { Search } from "lucide-react";
import { useTranslation } from "react-i18next";

import type {
  PlayerStatusFilter,
  PlayersPageQuery,
  PositionFilter,
  StatusCounts,
} from "../../services/playersService";
import { translatePositionLabel } from "../squad/SquadTab.helpers";
import { usePositionTable } from "../../hooks/usePositionGroups";
import type { PositionTable } from "../../lib/positionTable";
import { displayCurrencySymbol } from "../../lib/valueFormatting";
import { useSettingsStore } from "../../store/settingsStore";
import { RangeInput } from "./RangeInput";

const chip =
  "focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page motion-reduce:transition-none px-3 py-1.5 rounded-lg text-caption font-heading font-bold uppercase tracking-label transition-all";
const chipOn = `bg-selected-fill text-on-brand shadow-sm ${choiceContrast(true)}`;
const chipOff = `bg-panel text-fg-muted border border-line hover:text-fg ${choiceContrast(false)}`;

const STATUS_LABEL_KEY: Record<PlayerStatusFilter, string> = {
  all: "common.all",
  transfer: "transfers.transfer",
  loan: "transfers.loan",
  free_agent: "common.freeAgent",
  // On the transfer market "everyone you can approach" is what All means.
  available: "common.all",
};

/** The detailed positions a query's position tests stand for, whichever shorthand wrote them. */
function chosenPositions(positions: PositionFilter[], table: PositionTable): Set<string> {
  const chosen = new Set<string>();
  for (const filter of positions) {
    if ("exact" in filter) chosen.add(filter.exact);
    else for (const member of table.membersOf(filter.group)) chosen.add(member);
  }
  return chosen;
}

/** Writes a chosen set back, a fully chosen group as its shorthand so broad stored values match. */
function toPositionFilters(chosen: Set<string>, table: PositionTable): PositionFilter[] {
  const filters: PositionFilter[] = [];
  for (const group of table.lines()) {
    const members = table.membersOf(group);
    const inGroup = members.filter((member) => chosen.has(member));
    if (inGroup.length === members.length) filters.push({ group });
    else filters.push(...inGroup.map((exact) => ({ exact })));
  }
  return filters;
}

interface PositionGroupChipProps {
  group: string;
  chosen: Set<string>;
  open: boolean;
  onPress: () => void;
  onToggle: (position: string) => void;
}

function PositionGroupChip({ group, chosen, open, onPress, onToggle }: PositionGroupChipProps) {
  const { t } = useTranslation();
  const table = usePositionTable();
  const members = table.membersOf(group);
  const refinable = members.length > 1;
  const selected = members.filter((member) => chosen.has(member)).length;
  const active = selected > 0;
  const partial = active && refinable && selected < members.length;
  const label = t(`common.positionGroups.${group}`, { defaultValue: group });

  return (
    // The panel opens under its chip. In a narrow container that would cut it off, so there it is
    // placed against the whole row of chips.
    <div className="relative @max-[40rem]:static">
      <button
        type="button"
        onClick={onPress}
        aria-expanded={refinable ? open : undefined}
        aria-pressed={partial ? "mixed" : active}
        aria-label={
          partial
            ? t("transfers.positionGroupPartialSelection", {
                group: label,
                selected,
                total: members.length,
              })
            : label
        }
        className={`${chip} inline-flex items-center gap-1 ${active ? chipOn : chipOff} disabled:cursor-not-allowed disabled:opacity-50`}
      >
        {t(`common.posAbbr.${group}`)}
        {partial && (
          <span
            aria-hidden="true"
            className="bg-on-brand/20 text-caption px-1.5 py-0.5 rounded-full leading-none"
          >
            {selected}/{members.length}
          </span>
        )}
      </button>
      {refinable && open && (
        <div
          role="group"
          aria-label={t("transfers.refinePositionGroup", { group: label })}
          className="absolute left-0 top-full mt-1 z-20 w-max max-w-full min-w-[180px] p-2 rounded-lg bg-panel border border-line shadow-lg"
        >
          <div className="flex flex-wrap gap-1.5">
            {members.map((position) => {
              const on = chosen.has(position);
              const name = translatePositionLabel(t, position);
              return (
                <button
                  type="button"
                  key={position}
                  onClick={() => onToggle(position)}
                  aria-pressed={on}
                  aria-label={name}
                  title={name}
                  className={`${chip} px-2.5 py-1 rounded-md ${on ? chipOn : chipOff}`}
                >
                  {t(`common.posAbbr.${position}`)}
                </button>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}

// The backend reads ages as integers and ratings as 0-255; nothing real goes past 100, so a bound
// typed beyond it is held there instead of failing the whole page request.
const MAX_RANGE_BOUND = 100;

type RangeKey = "age_min" | "age_max" | "ovr_min" | "ovr_max";

const RANGES: { key: RangeKey; labelKey: string }[] = [
  { key: "age_min", labelKey: "players.filterAgeMin" },
  { key: "age_max", labelKey: "players.filterAgeMax" },
  { key: "ovr_min", labelKey: "players.filterOvrMin" },
  { key: "ovr_max", labelKey: "players.filterOvrMax" },
];

// The backend reads values as whole numbers: a longer figure would fail the whole page request.
const MAX_VALUE_BOUND = Number.MAX_SAFE_INTEGER;

interface ValueRangeProps {
  query: PlayersPageQuery;
  onChange: (patch: Partial<PlayersPageQuery>) => void;
  /** Each box takes the width it is given. */
  fill: boolean;
}

/** The two ends of the value range, typed in the currency the player chose and kept as typed. */
function ValueRange({ query, onChange, fill }: ValueRangeProps) {
  const { t } = useTranslation();
  // Drawn again when the currency changes: the settings can load after the list is on screen.
  useSettingsStore((state) => state.currency);
  const unit = displayCurrencySymbol();

  return (
    <>
      <RangeInput
        fill={fill}
        unit={unit}
        max={MAX_VALUE_BOUND}
        label={t("players.filterValueMin")}
        value={query.value_min}
        onChange={(value_min) => onChange({ value_min })}
      />
      <RangeInput
        fill={fill}
        unit={unit}
        max={MAX_VALUE_BOUND}
        label={t("players.filterValueMax")}
        value={query.value_max}
        onChange={(value_max) => onChange({ value_max })}
      />
    </>
  );
}

/** How many of the bounds a Filters button hides are set, value bounds included. */
function boundsSet(query: PlayersPageQuery): number {
  const bounds = [...RANGES.map(({ key }) => query[key]), query.value_min, query.value_max];
  return bounds.filter((bound) => bound !== null).length;
}

/** A yes-or-no choice beside the position groups, for a screen that offers one. */
interface PositionChoice {
  label: string;
  pressed: boolean;
  onChange: (pressed: boolean) => void;
}

interface PositionChipsProps {
  positions: PositionFilter[];
  onChange: (positions: PositionFilter[]) => void;
  choice?: PositionChoice;
  /** Takes the whole row, where the chips stand under the search box. */
  ownRow: boolean;
}

/** The position groups, each narrowed to exact positions in a panel of its own; one is open at a time. */
function PositionChips({ positions, onChange, choice, ownRow }: PositionChipsProps) {
  const { t } = useTranslation();
  const table = usePositionTable();
  const [openGroup, setOpenGroup] = useState<string | null>(null);
  const positionsRef = useRef<HTMLDivElement | null>(null);
  const chosen = chosenPositions(positions, table);
  const anyPosition = chosen.size === 0 && !choice?.pressed;

  useEffect(() => {
    if (!openGroup) return;
    const closeOnOutsideClick = (event: MouseEvent) => {
      if (positionsRef.current?.contains(event.target as Node)) return;
      setOpenGroup(null);
    };
    // Not a modal, so Escape only closes the panel and puts focus back on the chip that opened it.
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      positionsRef.current?.querySelector<HTMLElement>('[aria-expanded="true"]')?.focus();
      setOpenGroup(null);
    };
    document.addEventListener("mousedown", closeOnOutsideClick);
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("mousedown", closeOnOutsideClick);
      document.removeEventListener("keydown", closeOnEscape);
    };
  }, [openGroup]);

  const pressGroup = (group: string) => {
    const members = table.membersOf(group);
    if (members.length <= 1) {
      const next = new Set(chosen);
      if (next.has(group)) next.delete(group);
      else next.add(group);
      onChange(toPositionFilters(next, table));
      setOpenGroup(null);
      return;
    }
    // Pressing the chip whose panel is open just closes it: the player is done refining.
    if (openGroup === group) {
      setOpenGroup(null);
      return;
    }
    // A chip that has the whole group chosen takes it back, so a group can be un-chosen without
    // clearing the others; to refine, press it again and its panel opens.
    if (members.every((member) => chosen.has(member))) {
      const rest = new Set(chosen);
      for (const member of members) rest.delete(member);
      onChange(toPositionFilters(rest, table));
      return;
    }
    // Otherwise the group is chosen whole, which is a shortcut that keeps earlier picks elsewhere.
    onChange(toPositionFilters(new Set([...chosen, ...members]), table));
    setOpenGroup(group);
  };

  const togglePosition = (position: string) => {
    const next = new Set(chosen);
    if (next.has(position)) next.delete(position);
    else next.add(position);
    onChange(toPositionFilters(next, table));
  };

  return (
    <div
      ref={positionsRef}
      // Tabbing on closes the panel: it lies over what comes next. A blur to nowhere (another
      // window, a click where buttons take no focus) is not the user moving on.
      onBlur={(event) => {
        const next = event.relatedTarget;
        if (next && !event.currentTarget.contains(next)) setOpenGroup(null);
      }}
      className={`relative flex flex-wrap gap-1.5 ${ownRow ? "w-full" : ""}`}
    >
      <button
        type="button"
        onClick={() => {
          onChange([]);
          choice?.onChange(false);
          setOpenGroup(null);
        }}
        aria-pressed={anyPosition}
        aria-label={t("transfers.allPositions")}
        className={`${chip} ${anyPosition ? chipOn : chipOff}`}
      >
        {t("common.all")}
      </button>
      {table.lines().map((group) => (
        <PositionGroupChip
          key={group}
          group={group}
          chosen={chosen}
          open={openGroup === group}
          onPress={() => pressGroup(group)}
          onToggle={togglePosition}
        />
      ))}
      {choice && (
        <button
          type="button"
          onClick={() => choice.onChange(!choice.pressed)}
          aria-pressed={choice.pressed}
          className={`${chip} ${choice.pressed ? chipOn : chipOff}`}
        >
          {choice.label}
        </button>
      )}
    </div>
  );
}

interface FiltersButtonProps {
  count: number;
  open: boolean;
  panelId: string;
  onPress: () => void;
}

/** Opens the folded range boxes, and says how many are set while they are out of sight. */
function FiltersButton({ count, open, panelId, onPress }: FiltersButtonProps) {
  const { t } = useTranslation();

  return (
    <button
      type="button"
      onClick={onPress}
      aria-expanded={open}
      aria-controls={open ? panelId : undefined}
      className={`${chip} ${count > 0 ? chipOn : chipOff}`}
    >
      {t("players.filters")}
      {count > 0 ? ` (${count})` : ""}
    </button>
  );
}

interface PlayerListFiltersProps {
  query: PlayersPageQuery;
  onChange: (patch: Partial<PlayersPageQuery>) => void;
  /** The status chips this screen offers, in order. */
  statusOptions: PlayerStatusFilter[];
  /** What the backend counted for each status chip; the chips show them when given. */
  statusCounts?: StatusCounts;
  /** Offered where the user's club buys players: only those it can pay for. */
  showInBudget?: boolean;
  /** Overrides the search box's placeholder where the screen searches more (or less) than names. */
  searchPlaceholder?: string;
  /** Anything else this screen filters by (a team picker, say), shown at the end of the row. */
  trailing?: ReactNode;
  /** A position choice of the screen's own, shown after the groups and dropped by "All". */
  positionChoice?: PositionChoice;
  /** Puts the age, rating and value boxes behind a Filters button, for a screen short of height. */
  foldRanges?: boolean;
  /** Offers the value range beside age and rating, where players are looked for by price. */
  showValue?: boolean;
}

/**
 * The filters every list of players shares: search, position (a group, narrowed to exact
 * positions), status, age / rating / value ranges and, where it makes sense, "in budget". It
 * holds no filter state of its own beyond which panels are open: the query is the owner's.
 */
export default function PlayerListFilters({
  query,
  onChange,
  statusOptions,
  statusCounts,
  showInBudget = false,
  searchPlaceholder,
  trailing,
  positionChoice,
  foldRanges = false,
  showValue = false,
}: PlayerListFiltersProps) {
  const { t } = useTranslation();
  const [rangesOpen, setRangesOpen] = useState(false);
  const rangesId = useId();
  const ranges = (
    <>
      {RANGES.map(({ key, labelKey }) => (
        <RangeInput
          key={key}
          label={t(labelKey)}
          max={MAX_RANGE_BOUND}
          fill={foldRanges}
          value={query[key]}
          onChange={(value) => onChange({ [key]: value })}
        />
      ))}
      {showValue && <ValueRange query={query} onChange={onChange} fill={foldRanges} />}
    </>
  );

  return (
    <div className="flex flex-wrap gap-3 mb-4 items-center">
      {/* A folding screen puts Filters beside the search box, or under it where the box would be
          too narrow to read. */}
      <div className={`relative flex-1 ${foldRanges ? "min-w-56" : "min-w-[200px] max-w-sm"}`}>
        <Search className="w-4 h-4 absolute left-3 top-1/2 -translate-y-1/2 text-fg-subtle" />
        <input
          type="text"
          aria-label={searchPlaceholder ?? t("players.searchPlaceholder")}
          placeholder={searchPlaceholder ?? t("players.searchPlaceholder")}
          value={query.search ?? ""}
          onChange={(event) => onChange({ search: event.target.value || null })}
          className="w-full pl-9 pr-3 py-2 rounded-lg bg-sunken border border-line text-body text-fg placeholder:text-fg-subtle focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
        />
      </div>

      {foldRanges && (
        <>
          <FiltersButton
            count={boundsSet(query)}
            open={rangesOpen}
            panelId={rangesId}
            onPress={() => setRangesOpen((now) => !now)}
          />
          {trailing}
          {/* Straight after the button, where Tab goes next. Each range is a row, its two ends side by
              side and wide enough for their names in every language. */}
          {rangesOpen && (
            <div id={rangesId} className="grid w-full grid-cols-2 gap-1.5">
              {ranges}
            </div>
          )}
        </>
      )}

      <PositionChips
        positions={query.positions}
        onChange={(positions) => onChange({ positions })}
        choice={positionChoice}
        ownRow={foldRanges}
      />

      {/* Nothing to offer, nothing drawn: an empty box would still take its gap in the row. */}
      {(statusOptions.length > 0 || showInBudget) && (
        <div className="flex flex-wrap gap-1.5">
          {statusOptions.map((status) => (
            <button
              type="button"
              key={status}
              onClick={() => onChange({ status })}
              aria-pressed={query.status === status}
              className={`${chip} ${query.status === status ? chipOn : chipOff}`}
            >
              {t(STATUS_LABEL_KEY[status])}
              {statusCounts ? ` (${statusCounts[status]})` : ""}
            </button>
          ))}
          {showInBudget && (
            <button
              type="button"
              onClick={() => onChange({ in_budget: !query.in_budget })}
              aria-pressed={query.in_budget}
              title={t("transfers.affordableOnlyHint")}
              className={`${chip} ${query.in_budget ? chipOn : chipOff}`}
            >
              {t("transfers.affordableOnly")}
            </button>
          )}
        </div>
      )}

      {!foldRanges && (
        <>
          <div className="flex flex-wrap gap-1.5">{ranges}</div>
          {trailing}
        </>
      )}
    </div>
  );
}
