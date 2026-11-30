import { CrashReportPrompt } from "../diagnostics/CrashReportPrompt";

interface StartupPromptsProps {
  onReport: () => void;
  suspended: boolean;
}

export function StartupPrompts({ onReport }: StartupPromptsProps) {
  return <CrashReportPrompt onReport={onReport} />;
}
