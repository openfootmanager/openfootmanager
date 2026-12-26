import { useCallback, useState } from "react";

import { CrashReportPrompt } from "../diagnostics/CrashReportPrompt";
import type { ReportDraft } from "../diagnostics/ReportBugModal.helpers";
import { ChannelSaveCopyPrompt } from "./ChannelSaveCopyPrompt";
import { UpdatePrompt } from "./UpdatePrompt";

interface StartupPromptsProps {
  /** Open the bug report, prefilled with what the crash prompt knows. */
  onReport: (draft: ReportDraft) => void;
  /** Another dialog is open (the bug report), so nothing new may ask for focus. */
  suspended: boolean;
  /**
   * A career is starting or loading. The update offer waits, so no install starts and no restart
   * comes under a career that is about to open (#583). The other questions are not held by it.
   */
  busy?: boolean;
  /** A copy brought careers over from the stable build. */
  onSavesCopied?: () => void;
}

/**
 * The questions the main menu asks on launch, one at a time: the crash report first, then the
 * nightly's offer to copy the stable saves, then the update offer (#583). Two modal dialogs at
 * once would fight over focus.
 */
export function StartupPrompts({
  onReport,
  suspended,
  busy = false,
  onSavesCopied,
}: StartupPromptsProps) {
  const [crashPromptSettled, setCrashPromptSettled] = useState(false);
  const settleCrashPrompt = useCallback(() => setCrashPromptSettled(true), []);
  const [saveCopySettled, setSaveCopySettled] = useState(false);
  const settleSaveCopy = useCallback(() => setSaveCopySettled(true), []);

  return (
    <>
      <CrashReportPrompt onReport={onReport} onSettled={settleCrashPrompt} suspended={suspended} />
      {crashPromptSettled && !saveCopySettled && !suspended && (
        <ChannelSaveCopyPrompt onCopied={onSavesCopied} onSettled={settleSaveCopy} />
      )}
      {/* Kept mounted through a suspension: the backend looks for an update once per launch, so a
          remount would find nothing left to offer. */}
      {saveCopySettled && <UpdatePrompt suspended={suspended || busy} />}
    </>
  );
}
