import { type Dispatch, type SetStateAction, useEffect, useState } from "react";

import type { PlayerSelectionOptions } from "../../store/gameStore";
import {
  type DashboardProfileNavigationState,
  goBackDashboardProfile,
  navigateDashboardProfiles,
  openDashboardSearchPlayer,
  openDashboardSearchTeam,
  selectDashboardPlayer,
  selectDashboardTeam,
  type DashboardNavigateContext,
} from "./dashboardProfileNavigation";

const CLUB_TABS = new Set([
  "Squad",
  "Tactics",
  "Training",
  "Staff",
  "Scouting",
  "Youth",
  "Finances",
  "Transfers",
]);

type SetProfileNavigation = Dispatch<SetStateAction<DashboardProfileNavigationState>>;

export function useClubTabRedirect(
  isUnemployed: boolean,
  activeTab: string,
  setProfileNavigation: SetProfileNavigation,
) {
  useEffect(() => {
    if (isUnemployed && activeTab && CLUB_TABS.has(activeTab)) {
      setProfileNavigation((s) => navigateDashboardProfiles(s, "Home"));
    }
  }, [isUnemployed, activeTab, setProfileNavigation]);
}

export function useDashboardNavigation(setProfileNavigation: SetProfileNavigation) {
  // Counts the pages chosen from the sidebar's drawer: the drawer closes, and the page's heading
  // takes the focus so a keyboard player lands on the page, not back on the sidebar. A count, not a
  // flag, so choosing the page already open asks again, and nothing is left owed to a later
  // navigation that didn't come from the drawer.
  const [drawerChoices, setDrawerChoices] = useState(0);

  function handleNavClick(tab: string, options?: { fromDrawer: boolean }): void {
    if (options?.fromDrawer) setDrawerChoices((count) => count + 1);
    setProfileNavigation((currentState) => navigateDashboardProfiles(currentState, tab));
  }

  // After the render that shows the chosen page, so its heading is the one focused.
  useEffect(() => {
    if (drawerChoices === 0) return;
    document.querySelector<HTMLElement>("[data-page-title]")?.focus();
  }, [drawerChoices]);

  function handleNavigate(tab: string, context?: DashboardNavigateContext): void {
    setProfileNavigation((currentState) => navigateDashboardProfiles(currentState, tab, context));
  }

  function handleBack(): void {
    setProfileNavigation((currentState) => goBackDashboardProfile(currentState));
  }

  function selectPlayer(id: string, options?: PlayerSelectionOptions): void {
    setProfileNavigation((currentState) => selectDashboardPlayer(currentState, id, options));
  }

  function selectTeam(id: string): void {
    setProfileNavigation((currentState) => selectDashboardTeam(currentState, id));
  }

  function handleSelectSearchPlayer(playerId: string): void {
    setProfileNavigation((currentState) => openDashboardSearchPlayer(currentState, playerId));
  }

  function handleSelectSearchTeam(teamId: string): void {
    setProfileNavigation((currentState) => openDashboardSearchTeam(currentState, teamId));
  }

  return {
    onNavClick: handleNavClick,
    header: {
      onBack: handleBack,
      onSelectSearchPlayer: handleSelectSearchPlayer,
      onSelectSearchTeam: handleSelectSearchTeam,
    },
    links: { onNavigate: handleNavigate, onSelectPlayer: selectPlayer, onSelectTeam: selectTeam },
  };
}
