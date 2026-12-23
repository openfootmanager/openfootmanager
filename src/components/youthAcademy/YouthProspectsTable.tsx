// The youth academy's prospects as a table; each row has its menu on right-click and behind its
// actions button.
import { MoreVertical } from "lucide-react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { countryName } from "../../lib/countries";
import { traitsForLists } from "../../lib/playerKnowledge";
import { naturalPositionOf } from "../../lib/positions";
import ContextMenu, { type ContextMenuHandle, type ContextMenuItem } from "../ContextMenu";
import PlayerPositionBadge from "../PlayerPositionBadge";
import { TraitList } from "../TraitBadge";
import { CountryFlag, PlayerAvatar } from "../ui";
import type { YouthProspect } from "./YouthProspects";

export default function YouthProspectsTable({
  players,
  menuItemsFor,
  onSelectPlayer,
}: {
  players: YouthProspect[];
  menuItemsFor: (playerId: string) => ContextMenuItem[];
  onSelectPlayer?: (id: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const menuRefs = useRef<Map<string, ContextMenuHandle>>(new Map());
  const [openMenuPlayerId, setOpenMenuPlayerId] = useState<string | null>(null);

  return (
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="bg-gray-50 dark:bg-navy-800 border-b border-gray-200 dark:border-navy-600 text-xs">
                  <th className="py-3 px-4 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
                    {t("youthAcademy.player")}
                  </th>
                  <th className="py-3 px-4 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
                    {t("youthAcademy.pos")}
                  </th>
                  <th className="py-3 px-4 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 text-center">
                    {t("youthAcademy.age")}
                  </th>
                  <th className="py-3 px-4 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 text-center">
                    {t("youthAcademy.ovr")}
                  </th>
                  <th className="py-3 px-4 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400">
                    {t("youthAcademy.traits")}
                  </th>
                  <th className="py-3 px-4 font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 text-center">
                    {t("youthAcademy.condition")}
                  </th>
                  <th className="py-3 px-4 w-10">
                    <span className="sr-only">{t("common.actions")}</span>
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y divide-gray-100 dark:divide-navy-600">
                {players.map((player) => (
                    <ContextMenu
                      items={menuItemsFor(player.id)}
                      key={player.id}
                      ref={(handle) => {
                        if (handle) menuRefs.current.set(player.id, handle);
                        else menuRefs.current.delete(player.id);
                      }}
                      onOpenChange={(open) => {
                        setOpenMenuPlayerId((prev) => {
                          if (open) return player.id;
                          return prev === player.id ? null : prev;
                        });
                      }}
                    >
                      <tr
                        onClick={() => onSelectPlayer?.(player.id)}
                        className="hover:bg-gray-50 dark:hover:bg-navy-700/50 cursor-pointer transition-colors"
                      >
                        <td className="py-2.5 px-4">
                          <div className="flex items-center gap-3 min-w-0">
                            <PlayerAvatar player={player} />
                            <div className="min-w-0">
                              <p className="text-sm font-medium text-gray-800 dark:text-gray-200 truncate">
                                {player.full_name}
                              </p>
                              <div className="text-[10px] text-gray-400 dark:text-gray-500 flex items-center gap-1 mt-0.5">
                                <CountryFlag
                                  code={player.nationality}
                                  locale={i18n.language}
                                  className="text-xs leading-none"
                                />
                                <span>{countryName(player.nationality, i18n.language)}</span>
                              </div>
                            </div>
                          </div>
                        </td>
                        <td className="py-2.5 px-4">
                          <PlayerPositionBadge position={naturalPositionOf(player)} />
                        </td>
                        <td className="py-2.5 px-4 text-center">
                          <span className="text-sm font-heading font-bold text-gray-700 dark:text-gray-300 tabular-nums">
                            {player.age}
                          </span>
                        </td>
                        <td className="py-2.5 px-4 text-center">
                          <span className="text-sm font-heading font-bold text-gray-800 dark:text-gray-100 tabular-nums">
                            {player.ovr}
                          </span>
                        </td>
                        <td className="py-2.5 px-4">
                          <TraitList traits={traitsForLists(player.traits || [])} max={2} />
                        </td>
                        <td className="py-2.5 px-4 text-center">
                          <span
                            className={`text-xs font-heading font-bold tabular-nums ${
                              player.condition >= 70
                                ? "text-green-500"
                                : player.condition >= 40
                                  ? "text-yellow-500"
                                  : "text-red-500"
                            }`}
                          >
                            {player.condition}%
                          </span>
                        </td>
                        <td className="py-2.5 px-4" onClick={(e) => e.stopPropagation()}>
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              const rect = e.currentTarget.getBoundingClientRect();
                              menuRefs.current.get(player.id)?.open(rect.left, rect.bottom + 4);
                            }}
                            aria-label={t("common.playerActions", { name: player.match_name })}
                            aria-haspopup="menu"
                            aria-expanded={openMenuPlayerId === player.id}
                            className="rounded-md p-1.5 text-gray-400 hover:text-gray-700 dark:hover:text-gray-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary-400 transition-colors"
                          >
                            <MoreVertical className="h-4 w-4" />
                          </button>
                        </td>
                      </tr>
                    </ContextMenu>
                ))}
              </tbody>
            </table>
  );
}
