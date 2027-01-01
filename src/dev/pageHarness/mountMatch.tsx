import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import React, { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import { useTranslation } from "react-i18next";

import MatchLive from "../../components/match/MatchLive";
import { ThemeProvider } from "../../context/ThemeContext";
import { changeAppLanguage, type SupportedLanguageCode } from "../../i18n";
import type { MatchEvent, MatchSnapshot } from "../../store/liveMatchTypes";
import { STYLE_GUIDE_THEME_KEY, type StyleGuideOptions } from "../styleGuide/styleGuideOptions";
import * as fixture from "./fixture.generated";
import { fixtureHandlers } from "./fixtureAnswers";
import { createHarnessIpc } from "./harnessIpc";
import type { HarnessMatch } from "./harnessPage";
import { elementsPastEdge } from "./layoutProbe";
import { matchFixture } from "./matchFixture";

const nothing = () => {};

/** The live match with a parent that keeps its snapshot and events, as the match page does. */
function MatchHost({ opening, picksKeeper }: { opening: MatchSnapshot; picksKeeper: boolean }) {
  const { t } = useTranslation();
  const [snapshot, setSnapshot] = useState(opening);
  const [events, setEvents] = useState<MatchEvent[]>([]);
  const isAsked = snapshot.home_needs_keeper === true;

  // A script that only loads a page can't press the button that opens the list of players.
  useEffect(() => {
    if (!picksKeeper || !isAsked) return;
    const putInGoal = t("match.incident.putInGoal");
    const buttons = document.querySelectorAll<HTMLButtonElement>('[role="alertdialog"] button');
    [...buttons].find((button) => button.textContent === putInGoal)?.click();
  }, [picksKeeper, isAsked, t]);

  return (
    <MatchLive
      snapshot={snapshot}
      gameState={fixture.gameState}
      userSide="Home"
      isSpectator={false}
      importantEvents={events}
      preferredSpeed="fast"
      onSnapshotUpdate={setSnapshot}
      onImportantEvent={(event) => setEvents((current) => [...current, event])}
      onHalfTime={nothing}
      onFullTime={nothing}
    />
  );
}

/**
 * Mounts the live match on a fixture match that loses a player of the user's club in its first
 * minute here, so the prompt opens the way it does in a career: from a step that reports it.
 */
export async function mountMatchHarness(
  root: HTMLElement,
  match: HarnessMatch,
  options: StyleGuideOptions,
  language: SupportedLanguageCode,
): Promise<ReactDOM.Root> {
  await changeAppLanguage(language);
  const { snapshot, handlers } = matchFixture(match);
  const ipc = createHarnessIpc({ ...fixtureHandlers(options, language, null), ...handlers });
  mockWindows("main");
  mockIPC(ipc.handle, { shouldMockEvents: true });
  window.__pageHarness = {
    unanswered: ipc.unanswered,
    calls: ipc.calls,
    pastEdge: () => elementsPastEdge(root),
  };

  const reactRoot = ReactDOM.createRoot(root);
  reactRoot.render(
    <React.StrictMode>
      <ThemeProvider storageKey={STYLE_GUIDE_THEME_KEY}>
        <MatchHost opening={snapshot} picksKeeper={match === "goalkeeperPicker"} />
      </ThemeProvider>
    </React.StrictMode>,
  );
  return reactRoot;
}
