import { Cpu, Eye, Gamepad2 } from "lucide-react";

import type { AdvanceTimeState, MatchModeType } from "../../hooks/useAdvanceTime";
import type { DashboardMatchModeMeta } from "./DashboardHeader";

function matchModes(t: (key: string) => string): Record<MatchModeType, DashboardMatchModeMeta> {
  return {
    live: {
      label: t("continueMenu.goToField"),
      icon: <Gamepad2 className="w-4 h-4" />,
      desc: t("continueMenu.goToFieldDesc"),
    },
    spectator: {
      label: t("continueMenu.watchSpectator"),
      icon: <Eye className="w-4 h-4" />,
      desc: t("continueMenu.watchSpectatorDesc"),
    },
    delegate: {
      label: t("continueMenu.delegateAssistant"),
      icon: <Cpu className="w-4 h-4" />,
      desc: t("continueMenu.delegateAssistantDesc"),
    },
  };
}

export function dashboardAdvanceControls(advance: AdvanceTimeState, t: (key: string) => string) {
  const modeMeta = matchModes(t);
  const { matchMode, isAdvancing, showContinueMenu, setShowContinueMenu, setMatchMode } = advance;

  function handleToggleContinueMenu(): void {
    setShowContinueMenu(!showContinueMenu);
  }

  function handleSelectMatchMode(mode: MatchModeType): void {
    setMatchMode(mode);
    setShowContinueMenu(false);
  }

  return {
    header: {
      isAdvancing,
      matchMode,
      modeMeta,
      showContinueMenu,
      onContinue: advance.handleContinue,
      onSkipToMatchDay: advance.handleSkipToMatchDay,
      onToggleContinueMenu: handleToggleContinueMenu,
      onSelectMatchMode: handleSelectMatchMode,
    },
    overlays: {
      isAdvancing,
      matchMode,
      currentModeMeta: modeMeta[matchMode],
      handleConfirmMatch: advance.handleConfirmMatch,
      showMatchConfirm: advance.showMatchConfirm,
      setShowMatchConfirm: advance.setShowMatchConfirm,
      blockerModal: advance.blockerModal,
      setBlockerModal: advance.setBlockerModal,
      digestEntries: advance.digestEntries,
      digestStopReason: advance.digestStopReason,
      isDigestVisible: advance.isDigestVisible,
      isDigestRunning: advance.isDigestRunning,
      isDigestAborting: advance.isDigestAborting,
      onDigestContinueAfterBlocker: advance.resumeAfterBlocker,
      onDigestResume: advance.resumeDigest,
      onDigestSkipOn: advance.skipOn,
      onDismissDigest: advance.dismissDigest,
      onDigestStop: advance.abortDigest,
    },
  };
}
