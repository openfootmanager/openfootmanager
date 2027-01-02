import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import GenerationStep from "./WorldSelect";
import type { PackageInfo } from "./WorldSelect";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { year?: number; count?: number }) => {
      if (key === "worldSelect.summary.midSeason.generated") {
        return `worldSelect.summary.midSeason.generated:${options?.year ?? "missing"}:${options?.count ?? "missing"}`;
      }

      if (key === "worldSelect.historyDepth.applied") {
        return `worldSelect.historyDepth.applied:${options?.count ?? "missing"}`;
      }

      if (key === "worldSelect.historyDepth.option") {
        return `worldSelect.historyDepth.option:${options?.count ?? "missing"}`;
      }

      return key;
    },
  }),
}));

vi.mock("../ui", async () => ({
  Button: (await import("../ui/Button")).Button,
  Spinner: (await import("../ui/Spinner")).Spinner,
  ProgressBar: (await import("../ui/ProgressBar")).ProgressBar,
}));

vi.mock("../../utils/backendI18n", () => ({
  resolveBackendText: (value: string) => value,
}));

const baseProps = {
  isStarting: false,
  startYear: 2032,
  startPhase: "midSeason" as const,
  historyDepthYears: 24,
  onChangeHistoryDepthYears: vi.fn(),
  onStart: vi.fn(),
  onBack: vi.fn(),
  onClose: vi.fn(),
};

const dbPackage: PackageInfo = {
  id: "pkg-db",
  name: "Premier League",
  version: "1.0.0",
  author: "Test",
  description: "",
  license: "MIT",
  gameMinVersion: "1.0.0",
  packageType: "database",
  teamCount: 20,
  playerCount: 480,
  competitionCount: 1,
  namePoolCount: 0,
  countryCount: 0,
  confederationCount: 0,
  installedPath: "/path/to/pkg",
};

describe("GenerationStep (WorldSelect)", () => {
  /** Given 24 seasons, when the career starts, then the choice stays checked and locked until it ends. */
  it("locks every history option while the career starts", () => {
    const change = vi.fn();
    const step = (isStarting: boolean) => (
      <GenerationStep
        {...baseProps}
        activePackages={[]}
        isStarting={isStarting}
        onChangeHistoryDepthYears={change}
      />
    );
    const { rerender } = render(step(false));
    const six = () => screen.getByRole("radio", { name: "worldSelect.historyDepth.option:6" });
    expect(six()).toBeEnabled();

    rerender(step(true));

    const chosen = screen.getByRole("radio", { name: "worldSelect.historyDepth.option:24" });
    expect(chosen).toBeChecked();
    expect(chosen).toBeDisabled();
    expect(screen.getByRole("radio", { name: "worldSelect.historyDepth.none" })).toBeDisabled();
    expect(six()).toBeDisabled();
    expect(
      screen.getByRole("radio", { name: /worldSelect\.historyDepth\.option:12/ }),
    ).toBeDisabled();
    fireEvent.click(six());
    expect(change).not.toHaveBeenCalled();

    rerender(step(false));
    fireEvent.click(six());
    expect(change).toHaveBeenCalledWith(6);
  });

  it("shows history depth selector and summary when no database packages are active", () => {
    const onChangeHistoryDepthYears = vi.fn();

    render(
      <GenerationStep
        {...baseProps}
        onChangeHistoryDepthYears={onChangeHistoryDepthYears}
        activePackages={[]}
      />,
    );

    expect(screen.getByText("worldSelect.summary.midSeason.generated:2032:24")).toBeInTheDocument();
    expect(screen.getByText("worldSelect.historyDepth.applied:24")).toBeInTheDocument();
    expect(screen.getByText("worldSelect.summary.startYear")).toBeInTheDocument();

    fireEvent.click(screen.getByText("worldSelect.historyDepth.option:6"));

    expect(onChangeHistoryDepthYears).toHaveBeenCalledWith(6);
  });

  /**
   * Given an active database package, whose world is given the history its author did not write
   * When the world screen is shown with 24 seasons of history
   * Then the choice is there, and the summary speaks of a world with added history
   */
  it("lets the player choose the history of a package's world", () => {
    render(<GenerationStep {...baseProps} startPhase="seasonStart" activePackages={[dbPackage]} />);

    expect(screen.getByText("generation.coverage")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "worldSelect.historyDepth.option:24" })).toBeChecked();
    expect(screen.getByText("worldSelect.summary.seasonStart.hybrid")).toBeInTheDocument();
  });

  /**
   * Given an active database package
   * When the world screen is shown with no history chosen
   * Then the summary speaks of the world as its author made it
   */
  it("says that a package's world without history is its author's", () => {
    render(
      <GenerationStep
        {...baseProps}
        startPhase="seasonStart"
        historyDepthYears={0}
        activePackages={[dbPackage]}
      />,
    );

    expect(screen.getByText("worldSelect.summary.seasonStart.reference")).toBeInTheDocument();
  });
});
