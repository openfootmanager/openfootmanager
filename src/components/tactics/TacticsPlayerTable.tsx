import { MoreVertical } from "lucide-react";
import type { JSX } from "react";
import { type MutableRefObject, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useRatingTiers } from "../../hooks/useRatingTiers";
import { contextMenuPoint } from "../../lib/contextMenuPoint";
import { getPlayerOvr } from "../../lib/helpers";
import { getRoleOptions } from "../../lib/playerRoles";
import type { PlayerData, TeamMatchRolesData } from "../../store/gameStore";
import type { PlayerRole } from "../../store/types";
import type { TacticsLineup } from "../../store/generated/TacticsLineup";
import ContextMenu, { type ContextMenuHandle } from "../ContextMenu";
import {
  getPreferredPositions,
  type SquadSection,
  translatePositionAbbreviation,
  translatePositionLabel,
} from "../squad/SquadTab.helpers";
import {
  ConditionMeter,
  DataTable,
  type DataTableColumn,
  InjuryBadge,
  PlayerAvatar,
  PositionBadges,
  ProgressBar,
  RatingChip,
  Select,
} from "../ui";
import { buildTacticsPlayerContextMenuItems } from "./TacticsContextMenu.helpers";
import { buildTableRows, type TableGroup, type TableRow } from "./TacticsPlayerTable.helpers";

/** The screens' badge words for the backend's familiarity. */
const BADGE_FIT = { natural: "natural", can_play: "adapted", out_of_position: "out" } as const;

interface TacticsPlayerTableProps {
  /** The eleven, slot by slot. */
  starters: PlayerData[];
  /** Everyone else in the first-team roster. */
  others: PlayerData[];
  /** Each slot's position, by index, from the formation's layout: the fallback for a slot the backend's lineup doesn't describe yet. */
  slotPositions: readonly string[];
  /** The backend's lineup (`get_tactics_lineup`), or null until it has answered. */
  lineup: TacticsLineup | null;
  playerRoles?: Record<string, string>;
  matchRoles?: TeamMatchRolesData;
  selectedPlayerId: string | null;
  comparePlayerId: string | null;
  onTacticalSelect: (playerId: string, section: SquadSection) => void;
  onRoleChange: (playerId: string, role: PlayerRole) => void;
  /** The manager moved a starter's slot to another position of its line. */
  onSlotPositionChange: (slotIndex: number, position: string) => void;
  onOpenPlayerProfile: (playerId: string) => void;
  onAssignMatchRole?: (role: keyof TeamMatchRolesData, playerId: string) => void;
  onAssignBestFit: (playerId: string) => void;
  onPromoteBench: (playerId: string) => void;
  onDemoteStarter: (playerId: string) => void;
  onClearSelection: () => void;
}

/**
 * The Tactics player table: one row per pitch slot for the eleven, then the substitutes and the
 * reserves. Each row shows its number, position, picture, name, the positions he can play (with
 * the slot's fit), his role there, morale, condition and rating. Picking a name selects him for a
 * swap, as the list did; the row's menu (right-click or its button) holds the rest.
 */
export default function TacticsPlayerTable(props: TacticsPlayerTableProps): JSX.Element {
  const { t } = useTranslation();
  const tierOf = useRatingTiers();
  const menuRefs = useRef<Map<string, ContextMenuHandle>>(new Map());
  const [openMenuPlayerId, setOpenMenuPlayerId] = useState<string | null>(null);
  const rows = buildTableRows(
    props.starters,
    props.others,
    props.slotPositions,
    props.lineup,
    props.playerRoles,
  );
  const groupTitle: Record<TableGroup, string> = {
    xi: t("preMatch.startingXI"),
    substitutes: t("preMatch.substitutes"),
    reserves: t("tactics.reserves"),
  };
  const slotFocus = useRef<SlotFocus | null>(null);
  const columns = tableColumns(props, t, tierOf, slotFocus);

  return (
    <DataTable
      label={t("tactics.playerTable")}
      columns={columns}
      rows={rows}
      rowKey={(row) => row.player.id}
      rowName={(row) => row.player.match_name}
      scrollsItself
      groupOf={(row) => ({ key: row.group, title: groupTitle[row.group] })}
      rowTestId={(row) =>
        row.group === "xi" ? `xi-row-${row.player.id}` : `bench-player-${row.player.id}`
      }
      rowAccent={(row) =>
        row.player.id === props.selectedPlayerId || row.player.id === props.comparePlayerId
          ? "selected"
          : null
      }
      onRowContextMenu={(row, event) => {
        const point = contextMenuPoint(event, event.currentTarget);
        menuRefs.current.get(row.player.id)?.open(point.x, point.y);
      }}
      primaryAside={(row) =>
        row.player.injury ? <InjuryBadge injury={row.player.injury} /> : null
      }
      rowAction={{
        header: t("common.actions"),
        cell: (row) => (
          <ContextMenu
            items={buildTacticsPlayerContextMenuItems({
              isSelected: row.player.id === props.selectedPlayerId,
              matchRoles: props.matchRoles,
              onAssignBestFit: props.onAssignBestFit,
              onAssignMatchRole: props.onAssignMatchRole,
              onClearSelection: props.onClearSelection,
              onDemoteStarter: props.onDemoteStarter,
              onOpenProfile: props.onOpenPlayerProfile,
              onPromoteBench: props.onPromoteBench,
              onTacticalSelect: props.onTacticalSelect,
              player: row.player,
              section: row.group === "xi" ? "xi" : "bench",
              selectedPlayerId: props.selectedPlayerId,
              t,
            })}
            ref={(handle) => {
              if (handle) menuRefs.current.set(row.player.id, handle);
              else menuRefs.current.delete(row.player.id);
            }}
            onOpenChange={(open) =>
              setOpenMenuPlayerId((previous) =>
                open ? row.player.id : previous === row.player.id ? null : previous,
              )
            }
          >
            <button
              type="button"
              onClick={(event) => {
                const rect = event.currentTarget.getBoundingClientRect();
                menuRefs.current.get(row.player.id)?.open(rect.left, rect.bottom + 4);
              }}
              aria-label={t("common.playerActions", { name: row.player.match_name })}
              aria-haspopup="menu"
              aria-expanded={openMenuPlayerId === row.player.id}
              className="rounded-md p-1.5 text-fg-subtle hover:text-fg focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus"
            >
              <MoreVertical aria-hidden="true" className="h-4 w-4" />
            </button>
          </ContextMenu>
        ),
      }}
    />
  );
}

type Translate = ReturnType<typeof useTranslation>["t"];

function tableColumns(
  props: TacticsPlayerTableProps,
  t: Translate,
  tierOf: ReturnType<typeof useRatingTiers>,
  slotFocus: MutableRefObject<SlotFocus | null>,
): DataTableColumn<TableRow>[] {
  const describe = (position: string) => ({
    label: translatePositionAbbreviation(t, position),
    name: translatePositionLabel(t, position),
  });
  return [
    {
      key: "number",
      header: t("squad.jerseyNumber"),
      headerLabel: t("squad.jerseyNumberFull"),
      numeric: true,
      cell: (row) => row.player.jersey_number ?? "—",
    },
    {
      key: "position",
      header: t("common.position"),
      cell: (row) => {
        if (!row.position) return <span className="text-fg-subtle">—</span>;
        const { position, slotIndex, canBecome } = row;
        // A starter's slot can be moved within its line, to what the backend says it may become; a
        // slot with one position (the keeper's) or one the lineup has not described stays text.
        // The position it shows must be one of the list: a select falls back to its first option, and
        // would then name a position the slot does not have.
        if (
          row.group === "xi" &&
          slotIndex !== null &&
          canBecome &&
          canBecome.length > 1 &&
          canBecome.includes(position)
        ) {
          return (
            <SlotPositionSelect
              playerId={row.player.id}
              position={position}
              options={canBecome}
              label={`${t("tactics.slotPositionLabel")}: ${row.player.match_name}`}
              title={describe(position).name}
              optionLabel={(option) => describe(option).label}
              focusToRestore={slotFocus}
              onChange={(next) => {
                // The select is replaced while the backend answers what the slot may become; the
                // one who moved it by keyboard gets the focus back when it returns.
                slotFocus.current = { playerId: row.player.id, at: Date.now() };
                props.onSlotPositionChange(slotIndex, next);
              }}
            />
          );
        }
        return (
          <span className="font-heading font-bold tracking-label">{describe(position).label}</span>
        );
      },
    },
    {
      key: "player",
      header: t("common.player"),
      primary: true,
      cell: (row) => <PlayerName row={row} props={props} />,
    },
    {
      key: "positions",
      header: t("tactics.playablePositions"),
      // Folded into the row's details in a narrow table: the compact set (number, position, name,
      // role, morale, rating) is what fits the 592px the lineup has at the minimum window.
      drawer: true,
      cell: (row) => {
        const [natural, ...alternates] = getPreferredPositions(row.player);
        return (
          <span className="inline-flex items-center gap-2">
            <PositionBadges
              max={3}
              oneLine
              natural={natural}
              alternates={alternates}
              deployed={row.position ?? undefined}
              familiarity={row.familiarity ? BADGE_FIT[row.familiarity] : undefined}
              describe={describe}
            />
            {row.familiarity === "out_of_position" ? (
              <span className="text-caption font-semibold text-danger">
                {t("squad.outOfPosition")}
              </span>
            ) : null}
          </span>
        );
      },
    },
    {
      key: "role",
      header: t("tactics.playerRoleLabel"),
      cell: (row) => {
        if (row.group !== "xi" || !row.position) return <span className="text-fg-subtle">—</span>;
        const options = getRoleOptions(row.position, row.role);
        return (
          <Select
            selectSize="sm"
            value={row.role ?? "Standard"}
            aria-label={`${t("tactics.playerRoleLabel")}: ${row.player.match_name}`}
            onChange={(event) => {
              const role = options.find((option) => option === event.target.value);
              if (role) props.onRoleChange(row.player.id, role);
            }}
          >
            {options.map((role) => (
              <option key={role} value={role}>
                {t(`tactics.playerRoles.${role}`)}
              </option>
            ))}
          </Select>
        );
      },
    },
    {
      key: "morale",
      header: t("common.morale"),
      numeric: true,
      cell: (row) => (
        <span className="inline-flex w-20 items-center gap-2">
          <span className="w-6 tabular-nums">{row.player.morale}</span>
          <span className="flex-1">
            <ProgressBar value={row.player.morale} variant="muted" size="sm" />
          </span>
        </span>
      ),
    },
    {
      key: "condition",
      header: t("common.condition"),
      drawer: true,
      cell: (row) => (
        <ConditionMeter value={row.player.condition} status={row.player.condition_status} />
      ),
    },
    {
      key: "ovr",
      header: t("common.ovr"),
      numeric: true,
      cell: (row) => {
        const ovr = getPlayerOvr(row.player);
        return <RatingChip value={ovr} tier={tierOf(ovr)} />;
      },
    },
  ];
}

/** The name: the swap's pick button, with his picture. */
function PlayerName({
  row,
  props,
}: {
  row: TableRow;
  props: TacticsPlayerTableProps;
}): JSX.Element {
  const section: SquadSection = row.group === "xi" ? "xi" : "bench";
  return (
    <button
      type="button"
      data-testid={
        section === "xi" ? `xi-player-${row.player.id}` : `pitch-bench-player-${row.player.id}`
      }
      aria-pressed={row.player.id === props.selectedPlayerId}
      onClick={() => props.onTacticalSelect(row.player.id, section)}
      className="inline-flex min-w-0 items-center gap-2 rounded text-left focus:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus"
    >
      <PlayerAvatar player={row.player} />
      <span className="truncate font-semibold">
        {row.player.match_name || row.player.full_name}
      </span>
    </button>
  );
}

/** The player whose slot select the manager just committed, and when: the focus returns to it. */
interface SlotFocus {
  playerId: string;
  at: number;
}

/** How long after a commit a returning select takes the focus back, in milliseconds. */
const SLOT_FOCUS_WINDOW_MS = 5_000;

interface SlotPositionSelectProps {
  playerId: string;
  position: string;
  options: readonly string[];
  label: string;
  title: string;
  optionLabel: (option: string) => string;
  focusToRestore: MutableRefObject<SlotFocus | null>;
  onChange: (position: string) => void;
}

/**
 * The select of a starter's slot position. A move changes the game, so for a moment the backend has
 * not said what the slot may become and the select is drawn as text; when it comes back it takes the
 * focus again if its own commit just took it away, so a keyboard user is not left on the page.
 */
function SlotPositionSelect({
  playerId,
  position,
  options,
  label,
  title,
  optionLabel,
  focusToRestore,
  onChange,
}: SlotPositionSelectProps): JSX.Element {
  const wrapper = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const pending = focusToRestore.current;
    if (!pending || pending.playerId !== playerId) return;
    focusToRestore.current = null;
    if (Date.now() - pending.at > SLOT_FOCUS_WINDOW_MS) return;
    // Only when the focus was lost with the old control: another the user moved to is kept.
    if (document.activeElement && document.activeElement !== document.body) return;
    wrapper.current?.querySelector<HTMLElement>('[role="combobox"]')?.focus();
  }, [focusToRestore, playerId]);

  return (
    <span ref={wrapper}>
      <Select
        selectSize="2xs"
        value={position}
        title={title}
        aria-label={label}
        onChange={(event) => {
          const next = options.find((option) => option === event.target.value);
          // Choosing the position it already has asks for nothing (Enter on the highlighted
          // current option commits it).
          if (next && next !== position) onChange(next);
        }}
      >
        {options.map((option) => (
          <option key={option} value={option}>
            {optionLabel(option)}
          </option>
        ))}
      </Select>
    </span>
  );
}
