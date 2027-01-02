import { useEffect } from "react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";

import Dashboard from "../../pages/Dashboard";
import Settings from "../../pages/Settings";
import { useGameStore } from "../../store/gameStore";
import { HARNESS_PAGES, type HarnessPage, type HarnessProfile } from "./harnessPage";
import { JOB_OFFER } from "./offerCases";
import { profileCase } from "./profileCases";

/** Shown when the page navigates away, which a failed load does, so a capture can't pass blank. */
function LeftTheDashboard() {
  const location = useLocation();
  return (
    <p role="alert" className="p-4 text-body text-danger">
      The page left the dashboard for {location.pathname}: a command it needs is probably
      unanswered.
    </p>
  );
}

/**
 * Mounts the real dashboard on the fixture career. The career is marked active the way loading a
 * save marks it, and every backend call goes to the mocked IPC installed before this rendered.
 */
export function PageHarness({
  page,
  profile,
}: {
  page: HarnessPage;
  /** For the `profile` page: the state of the player it opens on. */
  profile: HarnessProfile;
}) {
  const hasActiveGame = useGameStore((state) => state.hasActiveGame);
  useEffect(() => {
    useGameStore.getState().setGameActive(true);
  }, []);

  if (!hasActiveGame) return null;
  return (
    <MemoryRouter initialEntries={["/dashboard"]}>
      <Routes>
        <Route
          path="/dashboard"
          element={
            <Dashboard
              initialTab={HARNESS_PAGES[page]}
              initialPlayerId={page === "profile" ? profileCase(profile).playerId : undefined}
              initialMessageId={page === "inbox" ? JOB_OFFER.id : undefined}
            />
          }
        />
        <Route path="/settings" element={<Settings />} />
        <Route path="*" element={<LeftTheDashboard />} />
      </Routes>
    </MemoryRouter>
  );
}
