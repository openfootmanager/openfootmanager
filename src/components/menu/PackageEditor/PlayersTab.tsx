import { CONTRAST_ROW_EDGE } from "../../ui/contrast";
import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { GeneratedAvatar } from "../../ui/GeneratedAvatar";
import { CountryFlag } from "../../ui/CountryFlag";
import { RatingChip } from "../../ui/RatingChip";
import { isValidCountryCode, normaliseNationality } from "../../../lib/countries";
import PlayerListFilters from "../../players/PlayerListFilters";
import { RangeInput } from "../../players/RangeInput";
import { PLAYERS_OPENING_QUERY } from "../../players/playersOpeningQuery";
import type { PlayersPageQuery } from "../../../services/playersService";
import { useAssetDataUrl } from "../../../hooks/useAssetDataUrl";
import { useRatingTiers } from "../../../hooks/useRatingTiers";
import { displayCurrencySymbol, formatVal, localDateIso } from "../../../lib/valueFormatting";
import { useSettingsStore } from "../../../store/settingsStore";
import { entityRowKey, repeatedIds } from "./helpers";
import {
  EntityListFooter,
  EntityListShell,
  EntityRowActions,
  EntityRowList,
  ExportCsvButton,
  FOCUS_PANEL,
} from "./shared";
import { buildTeamNameMap } from "./entityList.helpers";
import { authoredAge, authoredOverall, filterPlayerRows } from "./PlayersTab.helpers";
import type { PlayerDef, Position, TeamDef } from "./types";
import { usePositionTable } from "../../../hooks/usePositionGroups";

/**
 * The table's columns: the list column's width decides which are shown. The value column holds the
 * longest way a language writes a figure ("14,3 Mio. €"); the last, three 24px buttons at any scale.
 */
const COLUMNS =
  "grid gap-x-1 grid-cols-[minmax(0,1fr)_2rem_1.75rem_max(4.5rem,72px)] @min-[26rem]:grid-cols-[minmax(0,1fr)_2rem_2rem_1.75rem_1.75rem_4.25rem_max(4.5rem,72px)]";
/** A plain table row: two tight lines of text, and no space between rows. */
const ROW_HEIGHT_REM = 2.25;
// Replace the transparent edge with equal padding so names stay aligned with the chosen row.
const IDLE_EDGE = "forced-colors:border-l-0 forced-colors:pl-[calc(var(--spacing)*1.5+4px)]";
/** A column only the wide list has room for. */
const WIDE_ONLY = "hidden @min-[26rem]:block";
/** The same for a picture or a chip, which a line of text would set off its row's middle. */
const WIDE_ONLY_CENTRED = "hidden @min-[26rem]:flex items-center";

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
          className="w-7 h-7 rounded-full border border-line object-cover"
        />
      ) : (
        <GeneratedAvatar
          name={name}
          initials={name.slice(0, 2).toUpperCase()}
          className="w-7 h-7 text-caption"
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
  /** The package has photos, so every row keeps a place for one and the names line up. */
  showPhoto: boolean;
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
  showPhoto,
  isSelected,
  onSelect,
  onEdit,
  onDelete,
  onDuplicate,
}: PlayerRowProps) {
  const { t, i18n } = useTranslation();
  const tierOf = useRatingTiers();
  const [confirming, setConfirming] = useState(false);
  const name = playerName(player);
  const overall = authoredOverall(player);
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
      className={`group relative items-center border-b border-b-line border-l-4 px-1.5 transition-colors ${COLUMNS} ${
        isSelected
          ? `border-l-selected bg-selected-tint ${CONTRAST_ROW_EDGE}`
          : `border-l-transparent hover:bg-sunken ${IDLE_EDGE}`
      } ${onSelect ? "cursor-pointer" : ""}`}
      onClick={confirming ? undefined : onSelect}
    >
      <div className="flex min-w-0 items-center gap-2">
        {showPhoto && (
          <div className={WIDE_ONLY}>
            <PlayerAvatarCell player={player} projectDir={projectDir} />
          </div>
        )}
        <div
          className={`min-w-0 ${FOCUS_PANEL}`}
          data-full={[name, club].filter(Boolean).join(" · ")}
        >
          <p className="truncate text-caption font-bold leading-4 text-fg" title={name}>
            {name}
          </p>
          {club && (
            <p className="truncate text-caption leading-4 text-fg-muted" title={club}>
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
      <span className={WIDE_ONLY_CENTRED}>
        <span className="sr-only">{`${t("common.nationality")}: `}</span>
        {/* A code with no flag is shown as written rather than as a blank cell. */}
        {isValidCountryCode(normaliseNationality(player.nationality)) ? (
          <CountryFlag code={player.nationality} locale={i18n.language} className="w-5" />
        ) : (
          <span
            className="truncate text-caption text-fg-muted"
            title={player.nationality || undefined}
          >
            {player.nationality || openFigure}
          </span>
        )}
      </span>
      {overall === null ? (
        labelled(t("common.ovr"), null, WIDE_ONLY)
      ) : (
        <span className={WIDE_ONLY_CENTRED}>
          <RatingChip value={overall} tier={tierOf(overall)} />
        </span>
      )}
      {labelled(
        t("common.value"),
        player.value === null || player.value === undefined ? null : formatVal(player.value),
        WIDE_ONLY,
      )}
      <div className="flex justify-end">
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

/** A column's short name, with the full word on hover: each row says the full word itself. */
function ShortHeading({ short, full }: { short: string; full: string }) {
  const { t } = useTranslation();
  return (
    <abbr title={t(full)} className="no-underline">
      {t(short)}
    </abbr>
  );
}

/** The column names over the rows; each row names its own figures to a screen reader. */
function PlayerHeader() {
  const { t } = useTranslation();
  return (
    <div
      aria-hidden="true"
      className={`border-l-4 border-l-transparent ${IDLE_EDGE} px-1.5 text-caption font-medium text-fg-subtle ${COLUMNS}`}
    >
      <span className="truncate">{t("common.player")}</span>
      <span className="truncate">
        <ShortHeading short="scouting.pos" full="common.position" />
      </span>
      {/* A two-digit column: the heading is a short word, which the next one cannot run into. */}
      <span className="whitespace-nowrap">
        <ShortHeading short="common.ageShort" full="common.age" />
      </span>
      <span className={`whitespace-nowrap ${WIDE_ONLY}`}>
        <ShortHeading short="common.nationalityShort" full="common.nationality" />
      </span>
      <span className={`truncate ${WIDE_ONLY}`}>
        <ShortHeading short="common.ovr" full="playerProfile.overall" />
      </span>
      <span className={`truncate ${WIDE_ONLY}`} title={t("common.value")}>
        {t("common.value")}
      </span>
      <span />
    </div>
  );
}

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
  const [broadOnly, setBroadOnly] = useState(false);
  const today = localDateIso();
  // Values are shown and filtered in this currency, which can load after the list is on screen.
  const currency = useSettingsStore((state) => state.currency);
  const currencySymbol = displayCurrencySymbol();
  const addButton = useRef<HTMLButtonElement>(null);

  const teamNames = useMemo(() => buildTeamNameMap(teams), [teams]);
  // Of the whole package: a twin the filters hide is a twin all the same.
  const repeated = useMemo(() => repeatedIds(players), [players]);
  const { scoped, filtered, leftOut } = useMemo(
    () =>
      filterPlayerRows({
        players,
        youthOnly,
        query,
        broadOnly,
        teamNames,
        positions,
        today,
      }),
    [players, youthOnly, query, broadOnly, teamNames, positions, today, currency],
  );
  const showPhoto = scoped.some(({ player }) => Boolean(player.photo));
  const change = (patch: Partial<PlayersPageQuery>) => setQuery((now) => ({ ...now, ...patch }));
  const exportButton = onExportCsv && <ExportCsvButton onClick={onExportCsv} />;

  return (
    <div className="@container">
      <EntityListShell
        addLabel={youthOnly ? t("worldEditor.addYouthPlayer") : t("worldEditor.addPlayer")}
        onAdd={onAdd}
        addButtonRef={addButton}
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
              positionChoice={{
                label: t("worldEditor.broadPositionOnly"),
                pressed: broadOnly,
                onChange: setBroadOnly,
              }}
              foldRanges
              foldedExtra={
                <>
                  <RangeInput
                    fill
                    unit={currencySymbol}
                    label={t("players.filterValueMin")}
                    value={query.value_min}
                    onChange={(value_min) => change({ value_min })}
                  />
                  <RangeInput
                    fill
                    unit={currencySymbol}
                    label={t("players.filterValueMax")}
                    value={query.value_max}
                    onChange={(value_max) => change({ value_max })}
                  />
                </>
              }
              trailing={exportButton}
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
          itemKey={({ player }) => entityRowKey(player, repeated)}
          label={youthOnly ? t("worldEditor.sectionYouth") : t("worldEditor.sectionPlayers")}
          selectedIndex={selectedIndex}
          // Searching or filtering changes which rows the list holds: it goes back to its first.
          resetKey={JSON.stringify([query, broadOnly])}
          onSelect={onSelect}
          onEmptied={() => addButton.current?.focus()}
          rowHeightRem={ROW_HEIGHT_REM}
          gapRem={0}
          renderRow={({ player, i }) => (
            <PlayerRow
              player={player}
              club={player.club ? (teamNames.get(player.club) ?? player.club) : null}
              today={today}
              projectDir={projectDir}
              showPhoto={showPhoto}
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
