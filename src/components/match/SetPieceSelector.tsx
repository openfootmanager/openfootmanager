import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { PlayerData } from "../../store/gameStore";
import { getAttributeValueClassName } from "../../lib/playerAttributeDisplay";
import { Badge } from "../ui";
import { ArrowUpDown, Check } from "lucide-react";
import { usePositionTable } from "../../hooks/usePositionGroups";
import { inRankedOrder } from "../../lib/setPieceRanking";
import type { RankedTaker } from "../../store/generated/RankedTaker";

function getStatAttributeKey(label: string): string | null {
  switch (label) {
    case "SHO":
      return "shooting";
    case "COM":
      return "composure";
    case "PAS":
      return "passing";
    case "VIS":
      return "vision";
    case "LDR":
      return "leadership";
    case "TMW":
      return "teamwork";
    default:
      return null;
  }
}

/** The attributes a manager weighs for a job, as the chips on the closed selector show them. */
export function getSetPieceStats(role: string, p: PlayerData): { label: string; value: number }[] {
  const a = p.attributes;
  switch (role) {
    case "penalty":
      return [
        { label: "SHO", value: a.shooting },
        { label: "COM", value: a.composure },
      ];
    case "freekick":
      return [
        { label: "PAS", value: a.passing },
        { label: "VIS", value: a.vision },
        { label: "SHO", value: a.shooting },
      ];
    case "corner":
      return [
        { label: "PAS", value: a.passing },
        { label: "VIS", value: a.vision },
      ];
    case "captain":
    case "vicecaptain":
      return [
        { label: "LDR", value: a.leadership },
        { label: "TMW", value: a.teamwork },
      ];
    default:
      return [];
  }
}

export default function SetPieceSelector({
  label,
  icon,
  // Named `assignment`, not `role`: this is the football job (captain, penalty taker), and a
  // prop called `role` on a React component shadows the ARIA attribute of the same name. It was
  // never forwarded to the DOM, but every reader and every linter had to work that out.
  assignment,
  currentId,
  players,
  allSquad,
  ranking,
  onSelect,
}: {
  label: string;
  icon: React.ReactNode;
  assignment: string;
  currentId: string | null;
  players: { id: string; name: string; position: string }[];
  allSquad: PlayerData[];
  /**
   * Who may do the job, best first, as the backend ranks them. Until it has answered the players
   * are listed as they line up, with no score.
   */
  ranking: RankedTaker[] | undefined;
  onSelect: (id: string) => void;
}) {
  const { t } = useTranslation();
  const positions = usePositionTable();
  const [expanded, setExpanded] = useState(false);
  const currentPlayer = players.find((p) => p.id === currentId);
  const currentSquad = allSquad.find((sp) => sp.id === currentId);
  const currentStats = currentSquad ? getSetPieceStats(assignment, currentSquad) : null;

  const candidates = inRankedOrder(players, ranking);

  function getTranslatedStatLabel(label: string): string {
    const attributeKey = getStatAttributeKey(label);

    if (!attributeKey) {
      return label;
    }

    return t(`common.attributes.${attributeKey}`, { defaultValue: label });
  }

  function getTranslatedPositionAbbreviation(position: string): string {
    const normalizedPosition = positions.groupOf(position);

    return t(`common.posAbbr.${normalizedPosition}`, {
      defaultValue: normalizedPosition.substring(0, 3).toUpperCase(),
    });
  }

  return (
    <div className="mb-4 last:mb-0">
      <button
        type="button"
        onClick={() => setExpanded(!expanded)}
        className="w-full flex items-center gap-3 p-3 rounded-lg bg-gray-100 hover:bg-gray-200 dark:bg-navy-700/50 dark:hover:bg-navy-700 transition-colors"
      >
        {icon}
        <div className="flex-1 text-left">
          <p className="text-xs font-heading font-bold uppercase tracking-widest text-gray-500 dark:text-gray-400">
            {label}
          </p>
          <p className="text-sm text-gray-800 dark:text-gray-200 font-medium">
            {currentPlayer ? currentPlayer.name : t("match.notAssigned")}
          </p>
        </div>
        {currentStats && (
          <div className="hidden flex-wrap items-center justify-end gap-2 md:flex">
            {currentStats.map((s) => (
              <span
                key={s.label}
                title={getTranslatedStatLabel(s.label)}
                className="inline-flex items-center gap-1 rounded-md border border-gray-200 dark:border-white/10 bg-white dark:bg-navy-800 px-2 py-1 text-xs font-heading font-bold text-gray-800 dark:text-gray-100"
              >
                <span className="text-gray-600 dark:text-gray-300">
                  {getTranslatedStatLabel(s.label)}
                </span>
                <span className={getAttributeValueClassName(s.value)}>{s.value}</span>
              </span>
            ))}
          </div>
        )}
        <ArrowUpDown className="w-4 h-4 text-gray-500 dark:text-gray-400" />
      </button>

      {expanded && (
        <div className="mt-1 bg-white dark:bg-navy-700 rounded-lg border border-gray-200 dark:border-navy-600 p-2 flex flex-col gap-0.5 max-h-56 overflow-auto">
          {candidates.map((p) => {
            const isCurrent = p.id === currentId;
            return (
              <button
                type="button"
                key={p.id}
                aria-pressed={isCurrent}
                onClick={() => {
                  onSelect(p.id);
                  setExpanded(false);
                }}
                className={`flex items-center gap-2 px-2 py-1.5 rounded text-left transition-colors ${
                  isCurrent
                    ? "bg-primary-500/20 text-selected"
                    : "hover:bg-gray-100 dark:hover:bg-navy-600 text-gray-700 dark:text-gray-300"
                }`}
              >
                <span className="w-3 shrink-0">{isCurrent && <Check className="w-3 h-3" />}</span>
                <span className="min-w-0 flex-1 truncate text-sm font-medium">{p.name}</span>
                <Badge variant="neutral" size="sm">
                  {getTranslatedPositionAbbreviation(p.position)}
                </Badge>
                {p.score !== null && (
                  <span
                    className={`w-7 shrink-0 text-right text-xs font-heading font-bold tabular-nums ${getAttributeValueClassName(p.score)}`}
                  >
                    {p.score}
                  </span>
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
