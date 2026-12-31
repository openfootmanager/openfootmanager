import { useState } from "react";
import { useTranslation } from "react-i18next";

interface GroupNameInputProps {
  name: string;
  onRename: (name: string) => Promise<void>;
}

export default function GroupNameInput({ name, onRename }: GroupNameInputProps) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<string | null>(null);
  const [submitted, setSubmitted] = useState<{ name: string } | null>(null);
  const currentName = submitted?.name ?? name;

  async function commit() {
    setDraft(null);
    if (draft === null || draft === currentName) return;

    const rename = { name: draft };
    setSubmitted(rename);
    await onRename(draft);
    // A reply only settles its own submission. A newer draft belongs to the next edit.
    setSubmitted((pending) => (pending === rename ? null : pending));
  }

  return (
    <input
      type="text"
      aria-label={t("training.groups.groupName")}
      value={draft ?? currentName}
      onChange={(event) => setDraft(event.currentTarget.value)}
      onBlur={commit}
      onKeyDown={(event) => {
        // Some input methods report only keyCode 229 when confirming composed text.
        if (event.nativeEvent.isComposing || event.keyCode === 229) return;
        if (event.key === "Escape") {
          event.stopPropagation();
          setDraft(null);
        } else if (event.key === "Enter") {
          event.preventDefault();
          void commit();
        }
      }}
      className="w-20 border-none bg-transparent font-heading text-caption font-bold uppercase tracking-wider text-fg focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
    />
  );
}
