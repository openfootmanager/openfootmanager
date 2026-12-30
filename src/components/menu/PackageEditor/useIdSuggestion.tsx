import { useEffectEvent, useLayoutEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { suggestPackageId } from "../../../services/packageEditorService";

export function useIdSuggestion(
  enabled: boolean,
  { id, name }: { id: string; name: string },
  setId: (id: string) => void,
) {
  const { t } = useTranslation();
  const [manual, setManual] = useState(!enabled || Boolean(id));
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const apply = useEffectEvent((value: string) => {
    if (id !== value) setId(value);
  });

  // A draft outlives its form when switching sections. Ask again on return
  // if the previous request never populated its id.
  useLayoutEffect(() => {
    if (!enabled || manual) return;
    let cancelled = false;
    apply("");
    setPending(Boolean(name.trim()));
    if (!name.trim()) {
      setFailed(false);
      return;
    }
    suggestPackageId(name)
      .then((value) => {
        if (cancelled) return;
        apply(value);
        setFailed(!value);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      })
      .finally(() => {
        if (!cancelled) setPending(false);
      });
    return () => {
      cancelled = true;
    };
  }, [enabled, manual, name]);

  function edit(value: string) {
    setManual(true);
    setPending(false);
    setFailed(false);
    setId(value);
  }

  const error = failed && (
    <p role="alert" className="text-caption text-danger">
      {t("worldEditor.idSuggestionFailed")}
    </p>
  );
  return { edit, pending, error, manual };
}
