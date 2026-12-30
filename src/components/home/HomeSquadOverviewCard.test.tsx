import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Scale } from "lucide-react";

import type { RatedTone } from "../../store/types";
import HomeSquadOverviewCard from "./HomeSquadOverviewCard";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "dashboard.training") return "Training";
      if (key === "home.squadOverview") return "Squad Overview";
      if (key === "home.avgCondition") return "Avg Condition";
      if (key === "clubRating.label") return "Club OVR";
      if (key === "home.exhaustedPlayers") return `${params?.count} exhausted players`;
      if (key === "home.scheduleLabel") return "Schedule";
      if (key === "common.trainingFocuses.Physical") return "Physical";
      return key;
    },
  }),
}));

describe("HomeSquadOverviewCard", () => {
  it("renders squad overview metrics and schedule summary", () => {
    render(
      <HomeSquadOverviewCard
        avgCondition={78}
        avgConditionTone="good"
        clubOvr={64}
        exhaustedCount={2}
        scheduleIcon={<Scale className="w-3.5 h-3.5" />}
        scheduleColorClass="text-primary-500"
        scheduleLabel="Balanced"
        focus="Physical"
      />,
    );

    expect(screen.getByText("Squad Overview")).toBeInTheDocument();
    expect(screen.getByText("78%")).toBeInTheDocument();
    expect(screen.getByText("Club OVR")).toBeInTheDocument();
    expect(screen.getByText("64")).toBeInTheDocument();
    expect(screen.getByText("2 exhausted players")).toBeInTheDocument();
    expect(screen.getByText("Balanced")).toBeInTheDocument();
    expect(screen.getByText("Physical")).toBeInTheDocument();
  });

  /**
   * Given no average condition (the backend has not answered, or no healthy first-team player)
   * When the card renders
   * Then it shows a dash, not 0%.
   */
  it("shows a dash instead of 0% when there is no average condition", () => {
    render(
      <HomeSquadOverviewCard
        avgCondition={null}
        avgConditionTone={null}
        clubOvr={64}
        exhaustedCount={0}
        scheduleIcon={<Scale className="w-3.5 h-3.5" />}
        scheduleColorClass="text-primary-500"
        scheduleLabel="Balanced"
        focus="Physical"
      />,
    );

    expect(screen.getByText("—")).toBeInTheDocument();
    expect(screen.queryByText("0%")).not.toBeInTheDocument();
  });

  /**
   * Given an average of 90 that the backend's band rule paints bad
   * When the card draws the average's bar
   * Then the bar is filled in the backend's tone, not the green a 70-up threshold picked.
   */
  it("paints the average condition bar in the backend's tone", () => {
    renderWithAverage(90, "bad");
    const fill = screen.getByRole("progressbar", { name: "Avg Condition" }).firstElementChild;
    expect(fill).toHaveClass("bg-tone-bad-solid");
    expect(fill).not.toHaveClass("bg-positive-solid");
  });

  /**
   * Given no average condition (the backend has not answered, or no healthy first-team player)
   * When the card renders
   * Then no progress bar is announced: "Avg Condition 0%" would read out a number that doesn't
   * exist.
   */
  it("exposes no progress bar while there is no average", () => {
    renderWithAverage(null, null);
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  /** Given no tone for the average yet, then the bar stays neutral rather than judge the number. */
  /**
   * Given a club the backend leaves unrated (it cannot field eleven) or has not answered for
   * When the card renders
   * Then its Club OVR reads "–", the dash every hidden rating uses, never 0
   */
  it("writes an unrated club's Club OVR as a dash", () => {
    render(
      <HomeSquadOverviewCard
        avgCondition={78}
        avgConditionTone="good"
        clubOvr={null}
        exhaustedCount={0}
        scheduleIcon={<Scale className="w-3.5 h-3.5" />}
        scheduleColorClass="text-primary-500"
        scheduleLabel="Balanced"
        focus="Physical"
      />,
    );

    expect(screen.getByText("–")).toBeInTheDocument();
    expect(screen.queryByText("0")).not.toBeInTheDocument();
  });

  it("leaves the average condition bar neutral without the backend's tone", () => {
    renderWithAverage(90, null);
    const fill = screen.getByRole("progressbar", { name: "Avg Condition" }).firstElementChild;
    expect(fill).toHaveClass("bg-fg-subtle");
    expect(fill).not.toHaveClass("bg-positive-solid");
  });
});

function renderWithAverage(avgCondition: number | null, avgConditionTone: RatedTone | null) {
  render(
    <HomeSquadOverviewCard
      avgCondition={avgCondition}
      avgConditionTone={avgConditionTone}
      clubOvr={64}
      exhaustedCount={0}
      scheduleIcon={<Scale className="w-3.5 h-3.5" />}
      scheduleColorClass="text-primary-500"
      scheduleLabel="Balanced"
      focus="Physical"
    />,
  );
}
