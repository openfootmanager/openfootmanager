import React from "react";
import ReactDOM from "react-dom/client";

import "../../App.css";
import { ThemeProvider } from "../../context/ThemeContext";
import { i18nReady } from "../../i18n";
import {
  readHarnessBoard,
  readHarnessLanguage,
  readHarnessMatch,
  readHarnessOffer,
  readHarnessPage,
  readHarnessProfile,
  readHarnessWorlds,
} from "../pageHarness/harnessPage";
import { StyleGuide } from "./StyleGuide";
import {
  applyStyleGuideOptions,
  readStyleGuideOptions,
  STYLE_GUIDE_THEME_KEY,
} from "./styleGuideOptions";

const options = readStyleGuideOptions(window.location.search);
applyStyleGuideOptions(options, document.documentElement, localStorage);

const rootElement = document.getElementById("root");
const page = readHarnessPage(window.location.search);
const worlds = readHarnessWorlds(window.location.search);
const match = readHarnessMatch(window.location.search);
if (rootElement && worlds) {
  // ?page=worlds mounts the World Editor's home on a fixture library (src/dev/pageHarness/mountWorlds).
  void i18nReady
    .then(() => import("../pageHarness/mountWorlds"))
    .then(({ mountWorldsHarness }) =>
      mountWorldsHarness(rootElement, worlds, options, readHarnessLanguage(window.location.search)),
    );
} else if (rootElement && match) {
  // ?page=match mounts the live match as it loses a player (src/dev/pageHarness/mountMatch).
  void i18nReady
    .then(() => import("../pageHarness/mountMatch"))
    .then(({ mountMatchHarness }) =>
      mountMatchHarness(rootElement, match, options, readHarnessLanguage(window.location.search)),
    );
} else if (rootElement && page) {
  // ?page= mounts a real page on the fixture career instead of the guide (src/dev/pageHarness).
  void i18nReady
    .then(() => import("../pageHarness/mount"))
    .then(({ mountPageHarness }) =>
      mountPageHarness(
        rootElement,
        page,
        options,
        readHarnessLanguage(window.location.search),
        readHarnessProfile(window.location.search),
        readHarnessBoard(window.location.search),
        readHarnessOffer(window.location.search),
      ),
    );
} else if (rootElement) {
  void Promise.all([i18nReady, import("./guideFixtures")]).then(([, { installGuideFixtures }]) => {
    installGuideFixtures();
    ReactDOM.createRoot(rootElement).render(
      <React.StrictMode>
        <ThemeProvider storageKey={STYLE_GUIDE_THEME_KEY}>
          <StyleGuide options={options} />
        </ThemeProvider>
      </React.StrictMode>,
    );
  });
}
