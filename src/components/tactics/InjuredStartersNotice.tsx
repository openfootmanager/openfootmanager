import { type JSX, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../ui";
import type { InjuredStartersCover } from "./TacticsTab.helpers";
import type { useTacticsLineup } from "./useTacticsLineup";

interface InjuredStartersNoticeProps {
  state: Pick<ReturnType<typeof useTacticsLineup>, "injuredCover" | "handleKeepLineup">;
}

/**
 * Tells the manager that the eleven shown is not the one saved: a starter is injured, the match
 * fields somebody else for him, and Continue goes on warning until the manager saves an eleven
 * without him. Keeping it is the manager's choice, since the injured man otherwise gets his place
 * back once he is fit.
 */
export default function InjuredStartersNotice({
  state: { injuredCover, handleKeepLineup },
}: InjuredStartersNoticeProps): JSX.Element {
  const { t } = useTranslation();
  const [answer, setAnswer] = useState<"saved" | "refused" | null>(null);
  const keepButton = useRef<HTMLButtonElement>(null);
  const owesFocus = useRef(false);

  async function keepLineup(): Promise<void> {
    setAnswer(null);
    owesFocus.current = true;
    setAnswer((await handleKeepLineup()) ? "saved" : "refused");
  }

  // The button goes while the save is out, and the focus with it. Once it is answered the page's
  // heading takes the focus, or the button again if it was refused, unless the manager has gone on
  // to something else.
  useEffect(() => {
    if (!owesFocus.current || !answer) return;
    const next =
      answer === "saved"
        ? document.querySelector<HTMLElement>("[data-page-title]")
        : keepButton.current;
    if (!next) return;
    owesFocus.current = false;
    if (document.activeElement === document.body) next.focus();
  }, [answer, injuredCover]);

  // A notice that comes up later is about another injury, which the earlier "saved" says nothing of.
  const isShown = injuredCover !== null;
  useEffect(() => {
    if (isShown) setAnswer((last) => (last === "saved" ? null : last));
  }, [isShown]);

  const names = (players: InjuredStartersCover["injured"]) =>
    players.map((player) => player.match_name).join(", ");
  const saved = answer === "saved" ? t("tactics.tacticSaved") : "";

  return (
    <div
      className={
        injuredCover
          ? "flex flex-wrap items-center justify-between gap-3 rounded-lg border border-line bg-warning-tint px-4 py-2"
          : "sr-only"
      }
    >
      {/* There before it has anything to say, so that what it says is announced (ARIA22). */}
      <p role="status" className="text-body text-fg">
        {injuredCover
          ? t("tactics.injuredStarters.notice", {
              injured: names(injuredCover.injured),
              replacements: names(injuredCover.replacements),
            })
          : saved}
      </p>
      {injuredCover && (
        <Button
          ref={keepButton}
          type="button"
          variant="outline"
          size="sm"
          onClick={() => void keepLineup()}
        >
          {t("tactics.injuredStarters.keepLineup")}
        </Button>
      )}
    </div>
  );
}
