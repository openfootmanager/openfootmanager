import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { GeneratedAvatar } from "../../ui/GeneratedAvatar";
import { CountryFlag } from "../../ui/CountryFlag";
import { isValidCountryCode, normaliseNationality } from "../../../lib/countries";
import PlayerListFilters from "../../players/PlayerListFilters";
import { PLAYERS_OPENING_QUERY } from "../../players/playersOpeningQuery";
import type { PlayersPageQuery } from "../../../services/playersService";
import { useAssetDataUrl } from "../../../hooks/useAssetDataUrl";
import { displayMoneyToBase, formatVal, localDateIso } from "../../../lib/valueFormatting";
import { entityRowKey } from "./helpers";
import {
  EntityListFooter,
  EntityListShell,
  EntityRowActions,
  EntityRowList,
  ExportCsvButton,
  FOCUS_PANEL,
} from "./shared";
import { buildTeamNameMap } from "./entityList.helpers";
import { authoredAge, filterPlayerRows } from "./PlayersTab.helpers";
import type { PlayerDef, Position, TeamDef } from "./types";
import { usePositionTable } from "../../../hooks/usePositionGroups";

/** The table's columns: the list column's width decides which are shown. */
const COLUMNS =
  "grid gap-x-1.5 grid-cols-[minmax(0,1fr)_2.25rem_2rem_4.5rem] @min-[26rem]:grid-cols-[minmax(0,1fr)_2.25rem_2rem_1.5rem_2rem_4rem_4.5rem]";
/** A column only the wide list has room for. */
const WIDE_ONLY = "hidden @min-[26rem]:block";

const playerName = (player: PlayerDef) =>
  player.name || `${player.firstName} ${player.lastName}`.trim() || player.id;

interface PlayerAvatarCellProps {
  player: PlayerDef;
  projectDir?: string;
}

function PlayerAvatarCell({ player, projectDir }: PlayerAvatarCellProps) {
  const photoUrl = useAssetDataUrl(player.photo, projectDir);
  const name = playerName(player);

  return (
    <div aria-hidden="true" className="flex-shrink-0">
      {photoUrl ? (
        <img
          src={photoUrl}
          alt=""
          className="w-9 h-9 rounded-full border border-line object-cover"
        />
      ) : (
        <GeneratedAvatar
          name={name}
          initials={name.slice(0, 2).toUpperCase()}
          className="w-9 h-9"
        />
      )}
    </div>
  );
}

interface PlayerRowProps {
  player: PlayerDef;
  club: string | null;
  today: string;
  projectDir?: string;
  isSelected: boolean;
  onSelect?: () => void;
  onEdit: () => void;
  onDelete: () => void;
  onDuplicate?: () => void;
}

/**
 * One player of the table. Each figure carries its column's name for a screen reader, which reads
 * the row on its own; a dash is a figure the package leaves to the game.
 */
function PlayerRow({
  player,
  club,
  today,
  projectDir,
  isSelected,
  onSelect,
  onEdit,
  onDelete,
  onDuplicate,
}: PlayerRowProps) {
  const { t, i18n } = useTranslation();
  const [confirming, setConfirming] = useState(false);
  const name = playerName(player);
  const posAbbr = t(`common.posAbbr.${player.position as Position}`, {
    defaultValue: player.position.slice(0, 2).toUpperCase(),
  });
  // A dash alone is often not spoken, so a screen reader is told in words.
  const openFigure = (
    <>
      <span aria-hidden="true">—</span>
      <span className="sr-only">{t("players.decidedByGame")}</span>
    </>
  );
  const labelled = (label: string, value: React.ReactNode, className = "") => (
    <span className={`truncate text-caption tabular-nums text-fg-muted ${className}`}>
      <span className="sr-only">{`${label}: `}</span>
      {value ?? openFigure}
    </span>
  );

  return (
    <div
      className={`group relative items-center rounded-xl border px-2 transition-colors ${COLUMNS} ${
        isSelected
          ? "border-selected border-l-4 bg-selected-tint"
          : "border-line bg-panel hover:border-line-strong"
      } ${onSelect ? "cursor-pointer" : ""}`}
      aria-current={isSelected || undefined}
      onClick={confirming ? undefined : onSelect}
    >
      <div className="flex min-w-0 items-center gap-2">
        <div className={WIDE_ONLY}>
          <PlayerAvatarCell player={player} projectDir={projectDir} />
        </div>
        <div
          className={`min-w-0 ${FOCUS_PANEL}`}
          data-full={[name, club].filter(Boolean).join(" · ")}
        >
          <p
            className="truncate font-heading text-body font-bold uppercase tracking-wide text-fg"
            title={name}
          >
            {name}
          </p>
          {club && (
            <p className="truncate text-caption text-fg-muted" title={club}>
              {club}
            </p>
          )}
        </div>
      </div>
      <span className="truncate text-caption font-bold text-fg-muted">
        <span className="sr-only">{t(`common.positions.${player.position}`)}</span>
        <span aria-hidden="true">{posAbbr}</span>
      </span>
      {labelled(t("common.age"), authoredAge(player, today))}
      <span className={WIDE_ONLY}>
        <span className="sr-only">{`${t("common.nationality")}: `}</span>
        {/* A code with no flag is shown as written rather than as a blank cell. */}
        {isValidCountryCode(normaliseNationality(player.nationality)) ? (
          <CountryFlag code={player.nationality} locale={i18n.language} className="w-5" />
        ) : (
          <span className="block truncate text-caption text-fg-muted">
            {player.nationality || openFigure}
          </span>
        )}
      </span>
      {labelled(t("common.ovr"), player.overall, WIDE_ONLY)}
      {labelled(
        t("common.value"),
        player.value === null || player.value === undefined ? null : formatVal(player.value),
        WIDE_ONLY,
      )}
      {/* 24px targets that do not touch the other lists' rows. */}
      <div className="flex items-center justify-end [&_button]:rounded-md [&_button]:p-1 [&_button]:focus-visible:outline-none [&_button]:focus-visible:ring-2 [&_button]:focus-visible:ring-focus">
        <EntityRowActions
          confirming={confirming}
          onConfirmingChange={setConfirming}
          onEdit={onEdit}
          onDelete={onDelete}
          onDuplicate={onDuplicate}
          editLabel={t("worldEditor.editPlayer")}
          deleteLabel={t("worldEditor.deletePlayer")}
          duplicateLabel={t("worldEditor.duplicateEntity")}
        />
      </div>
    </div>
  );
}

/** The column names over the rows; each row names its own figures to a screen reader. */
function PlayerHeader() {
  const { t } = useTranslation();
  return (
    <div
      aria-hidden="true"
      className={`px-2 font-heading text-caption font-bold uppercase tracking-label text-fg-subtle ${COLUMNS}`}
    >
      <span className="truncate">{t("common.player")}</span>
      <span className="truncate">{t("scouting.pos")}</span>
      {/* The next column has no heading, so a long word for "Age" may run into it. */}
      <span className="whitespace-nowrap">{t("common.age")}</span>
      <span className={WIDE_ONLY} />
      <span className={`truncate ${WIDE_ONLY}`}>{t("common.ovr")}</span>
      <span className={`truncate ${WIDE_ONLY}`}>{t("common.value")}</span>
      <span />
    </div>
  );
}

interface ValueBoundProps {
  label: string;
  value: number | null;
  onChange: (value: number | null) => void;
}

/** A value bound, typed in the player's chosen currency. */
function ValueBound({ label, value, onChange }: ValueBoundProps) {
  return (
    <input
      type="number"
      inputMode="numeric"
      min={0}
      step={1}
      aria-label={label}
      placeholder={label}
      value={value ?? ""}
      onChange={(event) => {
        const typed = Number(event.target.value);
        const empty = event.target.value === "" || !Number.isFinite(typed);
        onChange(empty ? null : Math.max(0, Math.trunc(typed)));
      }}
      className="w-24 px-2 py-1.5 rounded-lg bg-sunken border border-line text-caption text-fg placeholder:text-fg-subtle outline-none focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
    />
  );
}

/** A typed bound in the base currency, as the package stores a value. */
const toBase = (typed: number | null) => (typed === null ? null : displayMoneyToBase(typed));

interface PlayersTabProps {
  players: PlayerDef[];
  teams?: TeamDef[];
  onAdd: () => void;
  onEdit: (index: number) => void;
  onDelete: (index: number) => void;
  onDuplicate?: (index: number) => void;
  onExportCsv?: () => void;
  selectedIndex?: number | null;
  onSelect?: (index: number) => void;
  projectDir?: string;
  youthOnly?: boolean;
}

export function PlayersTab({
  players,
  teams,
  onAdd,
  onEdit,
  onDelete,
  onDuplicate,
  onExportCsv,
  selectedIndex,
  onSelect,
  projectDir,
  youthOnly,
}: PlayersTabProps) {
  const { t } = useTranslation();
  const positions = usePositionTable();
  // The shared filters speak the players query; only its search, position and ranges apply here.
  const [query, setQuery] = useState<PlayersPageQuery>(PLAYERS_OPENING_QUERY);
  const today = localDateIso();

  const teamNames = useMemo(() => buildTeamNameMap(teams), [teams]);
  const { scoped, filtered, leftOut } = useMemo(
    () =>
      filterPlayerRows({
        players,
        youthOnly,
        query: { ...query, value_min: toBase(query.value_min), value_max: toBase(query.value_max) },
        teamNames,
        positions,
        today,
      }),
    [players, youthOnly, query, teamNames, positions, today],
  );
  const change = (patch: Partial<PlayersPageQuery>) => setQuery((now) => ({ ...now, ...patch }));
  const exportButton = onExportCsv && <ExportCsvButton onClick={onExportCsv} />;

  return (
    <div className="@container">
      <EntityListShell
        addLabel={youthOnly ? t("worldEditor.addYouthPlayer") : t("worldEditor.addPlayer")}
        onAdd={onAdd}
        emptyLabel={youthOnly ? t("worldEditor.noYouthPlayers") : t("worldEditor.noPlayers")}
        isEmpty={scoped.length === 0}
        searchSlot={
          scoped.length === 0 ? (
            exportButton
          ) : (
            <PlayerListFilters
              query={query}
              onChange={change}
              statusOptions={[]}
              searchPlaceholder={t("worldEditor.searchPlayers")}
              trailing={
                <>
                  <div className="flex flex-wrap gap-1.5">
                    <ValueBound
                      label={t("players.filterValueMin")}
                      value={query.value_min}
                      onChange={(value_min) => change({ value_min })}
                    />
                    <ValueBound
                      label={t("players.filterValueMax")}
                      value={query.value_max}
                      onChange={(value_max) => change({ value_max })}
                    />
                  </div>
                  {exportButton}
                </>
              }
            />
          )
        }
      >
        {/* Above the list: under thousands of rows nobody would see what a range left out. */}
        <EntityListFooter
          matches={filtered.length}
          hasRecords={scoped.length > 0}
          leftOut={leftOut}
        />
        {filtered.length > 0 && <PlayerHeader />}
        <EntityRowList
          rows={filtered}
          itemKey={({ player }) => entityRowKey(player)}
          label={youthOnly ? t("worldEditor.sectionYouth") : t("worldEditor.sectionPlayers")}
          selectedIndex={selectedIndex}
          // Searching or filtering changes which rows the list holds: it goes back to its first.
          resetKey={JSON.stringify(query)}
          onSelect={onSelect}
          renderRow={({ player, i }) => (
            <PlayerRow
              player={player}
              club={player.club ? (teamNames.get(player.club) ?? player.club) : null}
              today={today}
              projectDir={projectDir}
              isSelected={selectedIndex === i}
              onSelect={onSelect ? () => onSelect(i) : undefined}
              onEdit={() => onEdit(i)}
              onDelete={() => onDelete(i)}
              onDuplicate={onDuplicate ? () => onDuplicate(i) : undefined}
            />
          )}
        />
      </EntityListShell>
    </div>
  );
}
