import { useCallback, useState } from "react";

import { CrashReportPrompt } from "../diagnostics/CrashReportPrompt";
import { StableSaveCopyPrompt } from "./StableSaveCopyPrompt";

interface StartupPromptsProps {
  onReport: () => void;
  /** Another dialog is open (the bug report), so nothing new may ask for focus. */
  suspended: boolean;
  onSavesCopied?: () => void;
}

/**
 * The questions the main menu asks on launch, one at a time: the crash report first, then the
 * nightly's offer to copy the stable saves. Two modal dialogs at once would fight over focus.
 */
export function StartupPrompts({ onReport, suspended }: StartupPromptsProps) {
  const [crashPromptSettled, setCrashPromptSettled] = useState(false);
  const settleCrashPrompt = useCallback(() => setCrashPromptSettled(true), []);

  return (
    <>
      <CrashReportPrompt onReport={onReport} onSettled={settleCrashPrompt} />
      {crashPromptSettled && !suspended && <StableSaveCopyPrompt />}
    </>
  );
}
