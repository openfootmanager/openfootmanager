import { StrictMode } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeAll, beforeEach, expect, it, vi } from "vitest";
import { changeAppLanguage, i18nReady } from "../../i18n";
import { fetchMatchReport } from "../../services/scheduleService";
import { matchReport } from "../../test-utils/matchReport";
import { createPlayer } from "../../test-utils/factories";
import MatchReportWindow from "./MatchReportWindow";
import FixtureRow from "./FixtureRow";

vi.mock("../../services/scheduleService", () => ({ fetchMatchReport: vi.fn() }));

beforeAll(async () => {
  await i18nReady;
  await changeAppLanguage("en");
});

const read = vi.mocked(fetchMatchReport);
const details = { name: "Match Details" };
const first = { name: /North 1 - 0 South/ };
const second = { name: /South 0 - 1 North/ };

beforeEach(() => {
  read.mockReset();
  const clubs = { homeId: "n", awayId: "s", homeName: "North", awayName: "South" };
  render(
    <StrictMode>
      <MatchReportWindow
        careerToken={15}
        competitionId="league"
        teams={[]}
        players={[createPlayer(), createPlayer({ id: "provider", match_name: "T. Gray" })]}
      >
        <FixtureRow
          {...clubs}
          fixtureId="one"
          result={{ home_goals: 1, away_goals: 0 }}
          userTeamId={null}
          testId="first"
        />
        <FixtureRow
          homeId="s"
          awayId="n"
          homeName="South"
          awayName="North"
          fixtureId="two"
          result={{ home_goals: 0, away_goals: 1 }}
          userTeamId={null}
          testId="second"
        />
      </MatchReportWindow>
    </StrictMode>,
  );
});

function pendingRead() {
  let answer: (report: ReturnType<typeof matchReport>) => void = () => {
    throw new Error("Report was never requested");
  };
  read.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        answer = resolve;
      }),
  );
  return async () => act(async () => answer(matchReport()));
}

/** Given a slow read, when the player closes the window, then its answer stays off the page. */
it("discards a late report after closing", async () => {
  const answer = pendingRead();
  fireEvent.click(screen.getByRole("button", first));
  expect(screen.getByRole("status")).toHaveTextContent("Loading...");
  fireEvent.keyDown(screen.getByRole("dialog", details), { key: "Escape" });

  await answer();

  expect(screen.queryByRole("dialog", details)).toBeNull();
  expect(screen.getByRole("button", first)).toHaveFocus();
});

/** Given two requests, when the first finishes last, then only the second result remains. */
it("keeps the second match when the first report arrives late", async () => {
  const answer = pendingRead();
  read.mockResolvedValueOnce(null);
  fireEvent.click(screen.getByRole("button", first));
  fireEvent.click(screen.getByRole("button", second));
  expect(await screen.findByText("No details were kept for this match.")).toBeInTheDocument();

  await answer();

  const dialog = screen.getByRole("dialog", details);
  expect(dialog).toHaveTextContent("South 0 – 1 North");
  expect(dialog).toHaveTextContent("No details were kept for this match.");
  expect(dialog).not.toHaveTextContent("62%");
});

/** Given a match with no stored report, when opened, then it has no retry or invented statistics. */
it("distinguishes a missing report from a failed read", async () => {
  read.mockResolvedValue(null);
  fireEvent.click(screen.getByRole("button", first));
  expect(await screen.findByText("No details were kept for this match.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  expect(screen.queryByRole("heading", { name: "Quick Stats" })).toBeNull();
});

/** Given a failed read, when the player retries, then the same match opens with its report. */
it("retries a failed read for the same career and fixture", async () => {
  read.mockRejectedValueOnce(new Error("internal")).mockResolvedValueOnce(matchReport());
  fireEvent.click(screen.getByRole("button", first));
  expect(await screen.findByRole("alert")).toHaveTextContent("Could not load the match report.");
  expect(screen.getByRole("dialog", details)).not.toHaveTextContent("internal");

  fireEvent.click(screen.getByRole("button", { name: "Retry" }));

  expect(await screen.findByRole("heading", { name: "Quick Stats" })).toBeInTheDocument();
  expect(screen.getByRole("dialog", details)).toHaveTextContent("J. Smith (assist: T. Gray)");
  expect(read.mock.calls).toEqual([
    [15, "league", "one"],
    [15, "league", "one"],
  ]);
});

/** Given the app's strict mode, when a result opens, then the one click costs one read. */
it("reads only once when the match window mounts in strict mode", async () => {
  read.mockResolvedValue(matchReport());
  fireEvent.click(screen.getByRole("button", first));
  expect(await screen.findByRole("heading", { name: "Quick Stats" })).toBeInTheDocument();
  expect(read).toHaveBeenCalledTimes(1);
});

/** Given a closed request, when the same match opens again, then the first answer cannot win. */
it("ignores the first request on reopening the same score", async () => {
  const answer = pendingRead();
  read.mockResolvedValueOnce(null);
  fireEvent.click(screen.getByRole("button", first));
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.click(screen.getByRole("button", first));
  expect(await screen.findByText("No details were kept for this match.")).toBeInTheDocument();
  await answer();
  expect(screen.getByRole("dialog", details)).toHaveTextContent("No details were kept");
});

/** Given keyboard focus on Retry, when another read starts, then focus stays inside the dialog. */
it("keeps keyboard focus inside match details during a retry", async () => {
  read.mockRejectedValueOnce(new Error("unavailable"));
  const answer = pendingRead();
  fireEvent.click(screen.getByRole("button", first));
  const retry = await screen.findByRole("button", { name: "Retry" });
  retry.focus();

  fireEvent.click(retry);

  expect(screen.getByRole("status")).toHaveTextContent("Loading...");
  expect(screen.getByRole("dialog", details)).toHaveFocus();
  await answer();
  expect(screen.getByRole("dialog", details)).toHaveFocus();
});
