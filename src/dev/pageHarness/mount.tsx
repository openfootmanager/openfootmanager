import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import React from "react";
import ReactDOM from "react-dom/client";

import { ThemeProvider } from "../../context/ThemeContext";
import { changeAppLanguage, type SupportedLanguageCode } from "../../i18n";
import { STYLE_GUIDE_THEME_KEY, type StyleGuideOptions } from "../styleGuide/styleGuideOptions";
import { boardHandlers } from "./boardCases";
import { finalTableHandlers } from "./finalTableCase";
import { fixtureHandlers } from "./fixtureAnswers";
import { createHarnessIpc } from "./harnessIpc";
import { elementsPastEdge } from "./layoutProbe";
import type { HarnessBoard, HarnessOffer, HarnessPage, HarnessProfile } from "./harnessPage";
import { offerHandlers } from "./offerCases";
import { PageHarness } from "./PageHarness";

declare global {
  interface Window {
    /** What a screenshot or layout script reads once the page has settled. */
    __pageHarness?: { unanswered: string[]; calls: string[]; pastEdge: () => string[] };
  }
}

/**
 * Mounts `page` on the fixture career with the backend mocked: invoke, events and the window.
 * Returns the React root, so a test can unmount the page before it clears the mocks.
 */
export async function mountPageHarness(
  root: HTMLElement,
  page: HarnessPage,
  options: StyleGuideOptions,
  language: SupportedLanguageCode,
  profile: HarnessProfile = "own",
  board: HarnessBoard = "fixture",
  offer: HarnessOffer = "beforeSeason",
): Promise<ReactDOM.Root> {
  await changeAppLanguage(language);
  const ipc = createHarnessIpc({
    ...fixtureHandlers(options, language, page === "profile" ? profile : null),
    // The board's states are Home's; any other page keeps the generated career's answers.
    ...boardHandlers(page === "home" ? board : "fixture"),
    ...(page === "inbox" ? offerHandlers(offer) : {}),
    ...(page === "tournaments" ? finalTableHandlers() : {}),
  });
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
        <PageHarness page={page} profile={profile} />
      </ThemeProvider>
    </React.StrictMode>,
  );
  return reactRoot;
}
