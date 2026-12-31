import { useTranslation } from "react-i18next";

/** Load Game and the live region must describe the same files in the same words. */
export function SaveFileNotices({
  unread,
  uncompared,
}: {
  unread: string[];
  uncompared: string[];
}) {
  const { t, i18n } = useTranslation();
  const form = new Intl.PluralRules(i18n.language).select(uncompared.length);
  const key = form === "one" || form === "few" ? form : "other";
  return (
    <>
      {unread.length > 0 && (
        <p className="min-w-0 wrap-anywhere">
          {t("menu.unreadSaves", { files: unread.join(", ") })}
        </p>
      )}
      {uncompared.length > 0 && (
        <p className="min-w-0 wrap-anywhere">
          {t(`menu.uncheckedSaves.${key}`, {
            total: uncompared.length.toLocaleString(i18n.language),
            files: uncompared.join(", "),
          })}
        </p>
      )}
    </>
  );
}
