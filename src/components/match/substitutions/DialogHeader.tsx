import { RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";

import { DialogCloseButton, Tabs } from "../../ui";

export type DialogTab = "players" | "shape";

interface DialogHeaderProps {
  /** Ties each tab to its panel; the panels are the dialog's. */
  idPrefix: string;
  subsMade: number;
  maxSubs: number;
  tab: DialogTab;
  onTab: (tab: DialogTab) => void;
  onClose: () => void;
  busy: boolean;
}

/** The top of the substitutions dialog: its name, the substitutions used, the tabs and the close. */
export function DialogHeader({
  idPrefix,
  subsMade,
  maxSubs,
  tab,
  onTab,
  onClose,
  busy,
}: DialogHeaderProps) {
  const { t } = useTranslation();
  return (
    <header className="flex shrink-0 items-center gap-3 border-b border-line px-4 py-2">
      <RefreshCw aria-hidden="true" className="size-5 text-fg-muted" />
      <h2 className="font-heading text-heading font-semibold uppercase tracking-label">
        {t("match.substitutions")}
      </h2>
      <span className="rounded-full bg-hover px-2 text-caption font-semibold">
        {t("match.subsUsed", { used: subsMade, max: maxSubs })}
      </span>
      <span className="flex-1" />
      <Tabs
        idPrefix={idPrefix}
        label={t("match.substitutions")}
        tabs={[
          { id: "players", label: t("substitutions.tabPlayers") },
          { id: "shape", label: t("substitutions.tabShape") },
        ]}
        selectedId={tab}
        onSelect={(id) => onTab(id === "shape" ? "shape" : "players")}
      />
      <DialogCloseButton onClose={onClose} disabled={busy} />
    </header>
  );
}
