import { foldForSearch } from "../../lib/searchText";
import { choiceContrast } from "../ui/contrast";
import { useEffect, useRef, useState } from "react";
import { type GameStateData, type StaffData, useGameStore } from "../../store/gameStore";
import { visibleRatingText } from "../../lib/playerKnowledge";
import { getStaff, type StaffRow, type StaffSlice } from "../../services/staffService";
import { useListView } from "../../hooks/useListView";
import { Card, CardBody, Badge, CountryFlag, ProgressBar, RatingChip, ViewSwitch } from "../ui";
import { staffMenuItems } from "./StaffTab.menu";
import StaffTable from "./StaffTable";
import {
  UserCog,
  Search,
  UserPlus,
  UserMinus,
  Briefcase,
  Eye,
  Stethoscope,
  GraduationCap,
  Star,
} from "lucide-react";
import { formatWeeklyWage, getTeamName, shownAge } from "../../lib/helpers";
import { countryName } from "../../lib/countries";
import { useTranslation } from "react-i18next";
import { hireStaff, releaseStaff } from "../../services/staffService";
import { resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import ContextMenu from "../ContextMenu";
import type { DashboardNavigateContext } from "../dashboard/dashboardProfileNavigation";
import { PANEL_FOCUS_RING } from "../ui/focusRing";

interface StaffTabProps {
  gameState: GameStateData | null;
  onGameUpdate?: (state: GameStateData) => void;
  onNavigate?: (tab: string, context?: DashboardNavigateContext) => void;
}

const ROLE_ICONS: Record<string, React.ReactNode> = {
  AssistantManager: <Briefcase className="w-4 h-4" />,
  Coach: <GraduationCap className="w-4 h-4" />,
  Scout: <Eye className="w-4 h-4" />,
  Physio: <Stethoscope className="w-4 h-4" />,
};
const ROLE_COLORS: Record<string, string> = {
  AssistantManager: "text-blue-500",
  Coach: "text-primary-500",
  Scout: "text-accent-500",
  Physio: "text-red-400",
};

function bestAttr(s: StaffData): { key: string; value: number } {
  const attrs = [
    { key: "coaching", value: s.attributes.coaching },
    { key: "judgingAbility", value: s.attributes.judgingAbility },
    { key: "judgingPotential", value: s.attributes.judgingPotential },
    { key: "physiotherapy", value: s.attributes.physiotherapy },
  ];
  return attrs.reduce((a, b) => (b.value > a.value ? b : a));
}

export default function StaffTab({ gameState, onGameUpdate, onNavigate }: StaffTabProps) {
  const { t, i18n } = useTranslation();
  const { sessionState } = useGameStore();
  const [fetchedStaff, setFetchedStaff] = useState<StaffSlice | null>(null);
  const [view, setView] = useState<"mystaff" | "available">("mystaff");
  const [search, setSearch] = useState("");
  const [roleFilter, setRoleFilter] = useState<string | null>(null);
  const [actionLoading, setActionLoading] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  // The Table/Cards choice every list shares; `view` above is this page's own My staff/Available.
  const [listView, setListView] = useListView();
  /** The newest staff refresh asked for; an older one that answers late is dropped. */
  const latestRefresh = useRef(0);

  const teamId = sessionState?.manager?.team_id ?? gameState?.manager?.team_id ?? null;

  useEffect(() => {
    if (!teamId) return;
    // The first fetch takes a refresh number too, so a hire's refresh that answers before it wins.
    const refresh = ++latestRefresh.current;
    void getStaff(teamId)
      .then((slice) => {
        if (refresh === latestRefresh.current) setFetchedStaff(slice);
      })
      .catch(() => {});
    // Each accepted game revision asks again: who a club may sign follows its reputation rank, which
    // moves with the game (a season advanced elsewhere), and the cached slice would keep the old answer.
  }, [teamId, gameState?.revision]);

  const openScoutingWorkflowLabel = t("staff.openScoutingWorkflow");

  const myStaff: StaffRow[] =
    fetchedStaff?.team_staff ?? gameState?.staff.filter((s) => s.team_id === teamId) ?? [];
  const availableStaff: StaffRow[] =
    fetchedStaff?.available_staff ?? gameState?.staff.filter((s) => !s.team_id) ?? [];
  const assignments = fetchedStaff?.scouting_assignments ?? gameState?.scouting_assignments ?? [];
  const youthAssignments =
    fetchedStaff?.youth_scouting_assignments ?? gameState?.youth_scouting_assignments ?? [];

  const applyStaffUpdate = async (updated: GameStateData) => {
    onGameUpdate?.(updated);
    // The slice carries each member's rating, which the game state doesn't: ask for it again, and
    // fall back to the game state's staff (unrated) only if that fails. Two hires in quick
    // succession ask twice; only the newer answer may land, or a late older one would undo it.
    const refresh = ++latestRefresh.current;
    const refetched = teamId ? await getStaff(teamId).catch(() => null) : null;
    if (refresh !== latestRefresh.current) return;
    setFetchedStaff(
      refetched ?? {
        team_staff: updated.staff.filter((s) => s.team_id === teamId),
        available_staff: updated.staff.filter((s) => !s.team_id),
        scouting_assignments: updated.scouting_assignments,
        youth_scouting_assignments: updated.youth_scouting_assignments ?? [],
      },
    );
  };

  const handleHire = async (staffId: string) => {
    setActionLoading(staffId);
    setActionError(null);
    try {
      await applyStaffUpdate(await hireStaff(staffId));
    } catch (err) {
      setActionError(resolveTranslatedErrorMessage(err));
    } finally {
      setActionLoading(null);
    }
  };

  const handleRelease = async (staffId: string) => {
    setActionLoading(staffId);
    setActionError(null);
    try {
      await applyStaffUpdate(await releaseStaff(staffId));
    } catch (err) {
      setActionError(resolveTranslatedErrorMessage(err));
    } finally {
      setActionLoading(null);
    }
  };

  const displayStaff = view === "mystaff" ? myStaff : availableStaff;

  const needle = search.length >= 2 ? foldForSearch(search) : null;
  const filtered = displayStaff.filter((s) => {
    if (roleFilter && s.role !== roleFilter) return false;
    if (needle !== null) {
      // The name shown and the full name both find the person; which one is shown is the
      // backend's call (`display_name`).
      const names = [s.display_name, `${s.first_name} ${s.last_name}`];
      if (!names.some((name) => foldForSearch(name).includes(needle))) return false;
    }
    return true;
  });

  const roles = ["AssistantManager", "Coach", "Scout", "Physio"];

  /** A member's actions, the same on his card and on his table row. */
  const menuItemsFor = (staff: StaffRow) =>
    staffMenuItems(staff, {
      t,
      list: view,
      pendingId: actionLoading,
      onHire: handleHire,
      onRelease: handleRelease,
      onNavigate,
    });

  return (
    <div>
      {/* View toggle */}
      <div className="flex flex-wrap gap-3 mb-4 items-center">
        <div className="flex gap-2">
          <button
            type="button"
            aria-pressed={view === "mystaff"}
            onClick={() => setView("mystaff")}
            className={`${choiceContrast(view === "mystaff")} px-4 py-2 rounded-lg font-heading font-bold text-sm uppercase tracking-wider transition-all flex items-center gap-1.5 ${
              view === "mystaff"
                ? "bg-selected-fill text-on-brand shadow-md shadow-primary-500/20"
                : "bg-white dark:bg-navy-800 text-gray-500 dark:text-gray-400 border border-gray-200 dark:border-navy-600"
            }`}
          >
            <UserCog className="w-4 h-4" /> {t("staff.myStaff", { count: myStaff.length })}
          </button>
          <button
            type="button"
            aria-pressed={view === "available"}
            onClick={() => setView("available")}
            className={`${choiceContrast(view === "available")} px-4 py-2 rounded-lg font-heading font-bold text-sm uppercase tracking-wider transition-all flex items-center gap-1.5 ${
              view === "available"
                ? "bg-selected-fill text-on-brand shadow-md shadow-primary-500/20"
                : "bg-white dark:bg-navy-800 text-gray-500 dark:text-gray-400 border border-gray-200 dark:border-navy-600"
            }`}
          >
            <UserPlus className="w-4 h-4" />{" "}
            {t("staff.available", { count: availableStaff.length })}
          </button>
        </div>

        <div className="relative flex-1 min-w-[180px] max-w-xs">
          <Search className="w-4 h-4 absolute left-3 top-1/2 -translate-y-1/2 text-gray-400 dark:text-gray-500" />
          <input
            type="text"
            placeholder={t("staff.searchStaff")}
            aria-label={t("staff.searchStaff")}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            className="w-full pl-9 pr-3 py-2 rounded-lg bg-white dark:bg-navy-800 border border-gray-200 dark:border-navy-600 text-sm text-gray-800 dark:text-gray-200 placeholder-gray-400 dark:placeholder-gray-500 focus:outline-hidden focus:ring-2 focus:ring-primary-500/50"
          />
        </div>

        <div className="flex gap-1.5">
          <button
            type="button"
            aria-pressed={!roleFilter}
            onClick={() => setRoleFilter(null)}
            className={`${choiceContrast(!roleFilter)} px-3 py-1.5 rounded-lg text-xs font-heading font-bold uppercase tracking-wider transition-all ${
              !roleFilter
                ? "bg-selected-fill text-on-brand shadow-sm"
                : "bg-white dark:bg-navy-800 text-gray-500 dark:text-gray-400 border border-gray-200 dark:border-navy-600"
            }`}
          >
            {t("common.all")}
          </button>
          {roles.map((r) => (
            <button
              type="button"
              key={r}
              aria-pressed={roleFilter === r}
              onClick={() => setRoleFilter(roleFilter === r ? null : r)}
              className={`${choiceContrast(roleFilter === r)} px-3 py-1.5 rounded-lg text-xs font-heading font-bold uppercase tracking-wider transition-all flex items-center gap-1 ${
                roleFilter === r
                  ? "bg-selected-fill text-on-brand shadow-sm"
                  : "bg-white dark:bg-navy-800 text-gray-500 dark:text-gray-400 border border-gray-200 dark:border-navy-600"
              }`}
            >
              {ROLE_ICONS[r]} {t(`staff.roles.${r}`)}
            </button>
          ))}
        </div>
        <ViewSwitch value={listView} onChange={setListView} />
      </div>

      {actionError ? (
        <p
          role="alert"
          className="mb-4 rounded-lg border border-line bg-danger-tint px-4 py-2 text-body font-medium text-danger"
        >
          {actionError}
        </p>
      ) : null}

      {/* Staff grid */}
      {filtered.length === 0 ? (
        <div className="py-12 text-center">
          <UserCog className="w-12 h-12 text-gray-300 dark:text-navy-600 mx-auto mb-3" />
          <p className="text-sm text-gray-400 dark:text-gray-500">
            {view === "mystaff" ? t("staff.noStaffMatch") : t("staff.noAvailableStaff")}
          </p>
        </div>
      ) : listView === "table" ? (
        <StaffTable
          label={
            view === "mystaff"
              ? t("staff.myStaff", { count: myStaff.length })
              : t("staff.available", { count: availableStaff.length })
          }
          rows={filtered}
          menuItemsFor={menuItemsFor}
        />
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          {filtered.map((staff) => {
            const roleIcon = ROLE_ICONS[staff.role] || ROLE_ICONS.Coach;
            const roleColor = ROLE_COLORS[staff.role] || ROLE_COLORS.Coach;
            const age = shownAge(staff);
            const ovr = staff.rating;
            const best = bestAttr(staff);
            const isLoading = actionLoading === staff.id;
            const scoutingLoad =
              assignments.filter((a) => a.scout_id === staff.id).length +
              youthAssignments.filter((a) => a.scout_id === staff.id).length;
            const youthLoad = youthAssignments.filter((a) => a.scout_id === staff.id).length;
            const scoutingLoadLabel = `${scoutingLoad} ${t(
              scoutingLoad === 1 ? "staff.activeAssignment" : "staff.activeAssignments",
            )}`;
            const youthLoadLabel = `${youthLoad} ${t(
              youthLoad === 1 ? "staff.youthSearch" : "staff.youthSearches",
            )}`;
            const contextItems = menuItemsFor(staff);
            const staffCard = (
              <div data-testid={`staff-card-${staff.id}`} className="h-full">
                <Card className="h-full">
                  <CardBody>
                    <div className="flex items-start gap-4">
                      {/* Avatar */}
                      <div
                        className={`w-12 h-12 rounded-xl flex items-center justify-center ${roleColor} bg-gray-100 dark:bg-navy-700`}
                      >
                        {roleIcon}
                      </div>
                      <div className="flex-1 min-w-0">
                        <div className="flex items-center gap-2">
                          <h3 className="font-heading font-bold text-sm text-gray-800 dark:text-gray-100 uppercase tracking-wide truncate">
                            {staff.display_name}
                          </h3>
                          {ovr === undefined || staff.tier === undefined ? (
                            // A rating without its tier is not painted: the chip never picks one.
                            <Badge variant="neutral" size="md">
                              {visibleRatingText(null)} {t("common.ovr")}
                            </Badge>
                          ) : (
                            // The tone is the backend's tier among his own role (staff_tier).
                            <RatingChip value={ovr} tier={staff.tier} size="md" />
                          )}
                        </div>
                        <p className="text-xs text-gray-500 dark:text-gray-400 mt-0.5">
                          {t(`staff.roles.${staff.role}`)} — {t("common.age")} {age}
                          <span className="ml-1.5 inline-flex items-center gap-1 align-middle">
                            <CountryFlag
                              code={staff.nationality}
                              locale={i18n.language}
                              className="text-xs leading-none"
                            />
                            <span>{countryName(staff.nationality, i18n.language)}</span>
                          </span>
                          {staff.team_id && view === "available" && (
                            <span className="ml-1.5">
                              @ {getTeamName(gameState?.teams ?? [], staff.team_id, t)}
                            </span>
                          )}
                        </p>

                        {/* Specialization + Wage */}
                        <div className="flex flex-wrap gap-1.5 mt-1.5">
                          {staff.specialization && (
                            <span className="inline-flex items-center gap-1 text-[10px] bg-accent-50 dark:bg-accent-500/10 text-accent-600 dark:text-accent-400 px-1.5 py-0.5 rounded font-heading uppercase tracking-wider">
                              <Star className="w-3 h-3" />{" "}
                              {t(`staff.specializations.${staff.specialization}`)}
                            </span>
                          )}
                          {staff.wage > 0 && (
                            <span className="text-[10px] bg-gray-100 dark:bg-navy-700 text-gray-500 dark:text-gray-400 px-1.5 py-0.5 rounded font-heading uppercase tracking-wider">
                              {formatWeeklyWage(staff.wage, "compact")}
                            </span>
                          )}
                          {staff.role === "Scout" ? (
                            <span className="text-[10px] bg-primary-50 dark:bg-primary-500/10 text-fg-muted px-1.5 py-0.5 rounded font-heading uppercase tracking-wider">
                              {scoutingLoadLabel}
                            </span>
                          ) : null}
                          {staff.role === "Scout" && youthLoad > 0 ? (
                            <span className="text-[10px] bg-accent-50 dark:bg-accent-500/10 text-accent-600 dark:text-accent-400 px-1.5 py-0.5 rounded font-heading uppercase tracking-wider">
                              {youthLoadLabel}
                            </span>
                          ) : null}
                        </div>

                        {/* Attributes */}
                        <div className="grid grid-cols-2 gap-x-4 gap-y-1.5 mt-3">
                          <AttrBar
                            label={t("staff.attrs.coaching")}
                            value={staff.attributes.coaching}
                          />
                          <AttrBar
                            label={t("staff.attrs.judgingAbility")}
                            value={staff.attributes.judgingAbility}
                          />
                          <AttrBar
                            label={t("staff.attrs.judgingPotential")}
                            value={staff.attributes.judgingPotential}
                          />
                          <AttrBar
                            label={t("staff.attrs.physiotherapy")}
                            value={staff.attributes.physiotherapy}
                          />
                        </div>

                        <p className="text-xs text-gray-400 dark:text-gray-500 mt-2">
                          {t("staff.best")}:{" "}
                          <span className="font-medium text-gray-600 dark:text-gray-300">
                            {t(`staff.attrs.${best.key}`)} ({best.value})
                          </span>
                        </p>

                        {view === "available" && staff.refusal ? (
                          <p className="mt-2 text-caption font-medium text-danger">
                            {resolveTranslatedErrorMessage(staff.refusal)}
                          </p>
                        ) : null}

                        {staff.role === "Scout" && onNavigate ? (
                          <button
                            type="button"
                            className={`mt-3 text-xs font-heading font-bold uppercase tracking-wider text-selected hover:text-fg rounded-sm ${PANEL_FOCUS_RING}`}
                            onClick={() => onNavigate("Scouting")}
                          >
                            {openScoutingWorkflowLabel}
                          </button>
                        ) : null}
                      </div>

                      {/* Action button */}
                      {view === "mystaff" && (
                        <button
                          type="button"
                          disabled={isLoading}
                          onClick={() => handleRelease(staff.id)}
                          className={`p-2 rounded-lg bg-red-50 dark:bg-red-500/10 text-red-500 hover:bg-red-100 dark:hover:bg-red-500/20 transition-colors ${isLoading ? "opacity-50 pointer-events-none" : ""}`}
                          title={t("staff.releaseStaff")}
                        >
                          <UserMinus className="w-4 h-4" />
                        </button>
                      )}
                      {view === "available" && (
                        <button
                          type="button"
                          disabled={isLoading || Boolean(staff.refusal)}
                          onClick={() => handleHire(staff.id)}
                          className={`${PANEL_FOCUS_RING} p-2 rounded-lg bg-primary-50 dark:bg-primary-500/10 text-selected hover:bg-primary-100 dark:hover:bg-primary-500/20 transition-colors ${isLoading || staff.refusal ? "opacity-50 pointer-events-none" : ""}`}
                          title={t("staff.hireStaff")}
                        >
                          <UserPlus className="w-4 h-4" />
                        </button>
                      )}
                    </div>
                  </CardBody>
                </Card>
              </div>
            );

            return (
              <ContextMenu items={contextItems} key={staff.id}>
                {staffCard}
              </ContextMenu>
            );
          })}
        </div>
      )}
    </div>
  );
}

function AttrBar({ label, value }: { label: string; value: number }) {
  return (
    <div>
      <div className="flex justify-between text-xs mb-0.5">
        <span className="text-gray-500 dark:text-gray-400">{label}</span>
        <span
          className={`font-heading font-bold tabular-nums ${value >= 70 ? "text-tone-good" : value >= 50 ? "text-accent-500" : "text-gray-400"}`}
        >
          {value}
        </span>
      </div>
      <ProgressBar
        value={value}
        variant={value >= 70 ? "success" : value >= 50 ? "primary" : "accent"}
        size="sm"
      />
    </div>
  );
}
