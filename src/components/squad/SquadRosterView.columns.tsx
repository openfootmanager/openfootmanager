import type { TFunction } from "i18next";
import { type ReactNode, useMemo } from "react";

import { calcAge, getPlayerOvr } from "../../lib/helpers";
import {
  type ContractRiskLevel,
  contractExpiryLabel,
  getContractRiskBadgeVariant,
} from "../../lib/contractUtils";
import { formatDate } from "../../lib/dateFormatting";
import { attributeHeaders, type PlayerAttribute } from "../../lib/playerAttributes";
import { ratingTierClass } from "../../lib/ratingTier";
import type { RatingTier } from "../../services/squadService";
import type { PlayerData } from "../../store/gameStore";
import { traitsForLists } from "../../lib/playerKnowledge";
import { TraitList } from "../TraitBadge";
import {
  MoraleValue,
  Badge,
  ConditionMeter,
  CountryFlag,
  type DataTableColumn,
  InjuryBadge,
  PlayerAvatar,
  RatingChip,
} from "../ui";
import type { SquadListSortKey } from "./SquadRosterView.state";

interface SquadColumnContext {
  t: TFunction;
  language: string;
  tierOf: (rating: number) => RatingTier;
  riskLevelOf: (playerId: string) => ContractRiskLevel;
  /** The natural position and alternates, with where a starter is deployed: the roster's own. */
  renderPositions: (player: PlayerData) => ReactNode;
  /** The attributes the user wants beside the rating. */
  attributes: readonly PlayerAttribute[];
}

/** A column the roster sorts by: its key is the sort key, so a header asks for that sort. */
type SquadColumn = DataTableColumn<PlayerData> & { key: SquadListSortKey | "traits" };

/**
 * What a row says beside the name, outside its open button so a screen reader reads it: the
 * nationality, an injury (named, with the days left; it never folds away, unlike the contract
 * cell), and that the player starts, which the row's accent otherwise says only in colour.
 */
export function SquadNameAside({
  player,
  starting,
  t,
}: {
  player: PlayerData;
  starting: boolean;
  t: TFunction;
}) {
  return (
    <span className="flex shrink-0 items-center gap-1.5">
      <CountryFlag code={player.nationality} className="shrink-0 leading-none" />
      {player.injury ? <InjuryBadge injury={player.injury} showName={false} /> : null}
      {starting ? <span className="sr-only">{t("squad.startingXi")}</span> : null}
    </span>
  );
}

/**
 * The contract's one chip, as table C has it: an expiring or critical contract first (it needs the
 * manager), then a transfer or loan listing, then a stable contract.
 */
/** The contract's one chip, as the roster's table row and card both show it. */
export function contractChip(player: PlayerData, risk: ContractRiskLevel, t: TFunction) {
  if (risk === "critical")
    return {
      variant: getContractRiskBadgeVariant(risk),
      label: t("finances.contractRiskCritical"),
    };
  if (risk === "warning")
    return { variant: getContractRiskBadgeVariant(risk), label: t("finances.contractRiskWarning") };
  if (player.transfer_listed) return { variant: "accent" as const, label: t("transfers.transfer") };
  if (player.loan_listed) return { variant: "primary" as const, label: t("transfers.loan") };
  return { variant: getContractRiskBadgeVariant(risk), label: t("finances.contractRiskStable") };
}

/**
 * Table C's contract column, on one line: the chip and the month the contract ends (the full date
 * is its tooltip). The injury is beside the name.
 */
function ContractCell({ player, context }: { player: PlayerData; context: SquadColumnContext }) {
  const { t, language, riskLevelOf } = context;
  const chip = contractChip(player, riskLevelOf(player.id), t);
  return (
    <span className="flex items-center gap-1.5 text-caption text-fg-muted">
      <Badge variant={chip.variant} size="sm">
        {chip.label}
      </Badge>
      {player.contract_end ? (
        <span title={contractExpiryLabel(player.contract_end, language, t)}>
          {formatDate(player.contract_end, language, { month: "short", year: "numeric" })}
        </span>
      ) : (
        <span>—</span>
      )}
    </span>
  );
}

function rosterHeaders(t: TFunction) {
  const pos = t("squad.pos");
  // The default table needs no attribute translations, even on its first render.
  let names: ReturnType<typeof attributeHeaders> | undefined;
  return {
    jersey: t("squad.jerseyNumber"),
    jerseyLabel: t("squad.jerseyNumberFull"),
    name: t("common.name"),
    pos,
    traits: t("squad.traits"),
    age: t("common.age"),
    condition: t("common.condition"),
    morale: t("common.morale"),
    ovr: t("common.ovr"),
    contract: t("common.contract"),
    attribute(key: PlayerAttribute) {
      names ??= attributeHeaders(t, [pos]);
      return names[key];
    },
  };
}

function attributeColumn(
  attribute: PlayerAttribute,
  heading: Pick<SquadColumn, "header" | "headerLabel">,
  tierOf: SquadColumnContext["tierOf"],
): SquadColumn {
  return {
    key: attribute,
    ...heading,
    numeric: true,
    sortable: true,
    drawer: true,
    cell: ({ attributes }) => (
      <span className={ratingTierClass(tierOf(attributes[attribute]), "text")}>
        {attributes[attribute]}
      </span>
    ),
  };
}

/**
 * The roster's columns, as table C draws them. Traits, age, morale and the contract fold into a
 * row's details in a narrow window, and so do the chosen attributes that do not fit
 * (`SquadRosterTable`); the number, name, positions, condition and rating stay.
 */
export function useSquadRosterColumns(context: SquadColumnContext): SquadColumn[] {
  const { t, language, tierOf, renderPositions, attributes } = context;
  const headers = useMemo(() => rosterHeaders(t), [t, language]);
  return [
    {
      key: "jersey",
      header: headers.jersey,
      headerLabel: headers.jerseyLabel,
      numeric: true,
      sortable: true,
      cell: (player) => player.jersey_number ?? "—",
    },
    {
      key: "name",
      header: headers.name,
      primary: true,
      sortable: true,
      cell: (player) => (
        <span className="flex min-w-0 items-center gap-2">
          <PlayerAvatar player={player} />
          <span className="truncate font-semibold">{player.match_name}</span>
        </span>
      ),
    },
    { key: "pos", header: headers.pos, sortable: true, cell: renderPositions },
    {
      key: "traits",
      header: headers.traits,
      drawer: true,
      cell: (player) => (
        <TraitList traits={traitsForLists(player.traits || [])} size="xs" max={2} oneLine />
      ),
    },
    {
      key: "age",
      header: headers.age,
      numeric: true,
      sortable: true,
      drawer: true,
      cell: (player) => calcAge(player.date_of_birth),
    },
    {
      key: "condition",
      header: headers.condition,
      sortable: true,
      cell: (player) => (
        <ConditionMeter value={player.condition} status={player.condition_status} />
      ),
    },
    {
      key: "morale",
      header: headers.morale,
      numeric: true,
      sortable: true,
      drawer: true,
      cell: (player) => <MoraleValue value={player.morale} hasVisibleLabel />,
    },
    {
      key: "ovr",
      header: headers.ovr,
      sortable: true,
      cell: (player) => {
        const ovr = getPlayerOvr(player);
        return <RatingChip value={ovr} tier={tierOf(ovr)} />;
      },
    },
    ...attributes.map((key) => attributeColumn(key, headers.attribute(key), tierOf)),
    {
      key: "contract",
      header: headers.contract,
      sortable: true,
      drawer: true,
      cell: (player) => <ContractCell player={player} context={context} />,
    },
  ];
}
