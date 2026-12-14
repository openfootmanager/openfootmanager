import { useTranslation } from "react-i18next";

import { resolveBackendError } from "../../utils/backendI18n";

/** The engine's refusal of a formation or play style change, in words; nothing when none failed. */
export function ShapeFailure({ failure }: { failure: string | null }) {
  const { t } = useTranslation();
  if (!failure) return null;
  return (
    <p role="alert" className="text-caption text-danger">
      {t("match.shapeNotChanged", { reason: resolveBackendError(failure) })}
    </p>
  );
}
