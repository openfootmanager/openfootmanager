import { Columns3 } from "lucide-react";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import {
  ATTRIBUTE_GROUPS,
  knownAttributes,
  type PlayerAttribute,
} from "../../lib/playerAttributes";
import { Button, Checkbox, Dialog, DialogCloseButton } from "../ui";

interface SquadColumnsButtonProps {
  chosen: readonly PlayerAttribute[];
  onChange: (chosen: PlayerAttribute[]) => void;
}

/** Opens the choice of the attributes the squad list shows as columns. */
export function SquadColumnsButton({ chosen, onChange }: SquadColumnsButtonProps) {
  const { t } = useTranslation();
  const [isOpen, setIsOpen] = useState(false);
  const id = useId();

  const toggle = (attribute: PlayerAttribute) =>
    onChange(
      chosen.includes(attribute)
        ? chosen.filter((shown) => shown !== attribute)
        : knownAttributes([...chosen, attribute]),
    );

  return (
    <>
      <Button
        variant="outline"
        size="sm"
        icon={<Columns3 />}
        aria-haspopup="dialog"
        onClick={() => setIsOpen(true)}
      >
        {t("squad.columns")}
      </Button>
      {isOpen && (
        <Dialog
          labelledBy={`${id}-title`}
          describedBy={`${id}-hint`}
          onClose={() => setIsOpen(false)}
          dismissOnBackdrop
          className="max-h-full w-full max-w-2xl overflow-y-auto rounded-xl p-5"
        >
          <div className="flex items-start justify-between gap-3">
            <h2 id={`${id}-title`} className="font-heading text-lead font-bold text-fg">
              {t("squad.columnsTitle")}
            </h2>
            <DialogCloseButton onClose={() => setIsOpen(false)} />
          </div>
          <p id={`${id}-hint`} className="mt-1 text-body text-fg-muted">
            {t("squad.columnsHint")}
          </p>
          <div className="mt-4 grid grid-cols-2 gap-4 sm:grid-cols-4">
            {ATTRIBUTE_GROUPS.map(({ labelKey, attrs }) => (
              <fieldset key={labelKey}>
                <legend className="mb-2 font-heading text-caption font-bold text-fg-muted">
                  {t(labelKey)}
                </legend>
                {attrs.map((attribute) => (
                  <div key={attribute} className="flex items-center gap-2 py-1">
                    <Checkbox
                      id={`${id}-${attribute}`}
                      checked={chosen.includes(attribute)}
                      onChange={() => toggle(attribute)}
                    />
                    <label
                      htmlFor={`${id}-${attribute}`}
                      className="cursor-pointer text-body text-fg"
                    >
                      {t(`common.attributes.${attribute}`)}
                    </label>
                  </div>
                ))}
              </fieldset>
            ))}
          </div>
          <div className="mt-5 flex justify-end gap-2">
            <Button
              variant="ghost"
              size="sm"
              // aria-disabled, not disabled: clearing turns this button off while the focus is on
              // it, and a disabled button would drop the focus to the page.
              aria-disabled={chosen.length === 0}
              onClick={() => {
                if (chosen.length > 0) onChange([]);
              }}
              className="aria-disabled:cursor-not-allowed aria-disabled:opacity-50"
            >
              {t("common.clear")}
            </Button>
            <Button size="sm" onClick={() => setIsOpen(false)}>
              {t("common.close")}
            </Button>
          </div>
        </Dialog>
      )}
    </>
  );
}
