import { render, screen } from "@testing-library/react";
import type { ComponentPropsWithoutRef } from "react";
import { describe, expect, it, vi } from "vitest";

import PackageBuildStep from "./PackageBuildStep";
import type { PackageInfo } from "./WorldSelect";

const invoke = vi.fn().mockResolvedValue([]);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { count?: number }) =>
      options?.count === undefined ? key : `${key}:${options.count}`,
  }),
}));

vi.mock("../ui", () => ({
  Button: ({
    children,
    iconRight: _iconRight,
    ...props
  }: ComponentPropsWithoutRef<"button"> & { iconRight?: unknown }) => (
    <button {...props}>{children}</button>
  ),
}));

const namePack: PackageInfo = {
  id: "brazil-names",
  name: "Brazilian Name Pools",
  version: "1.0.0",
  author: "Test",
  description: "",
  license: "CC0-1.0",
  gameMinVersion: "0.3.0",
  packageType: "database",
  teamCount: 0,
  playerCount: 0,
  competitionCount: 0,
  namePoolCount: 40,
  countryCount: 3,
  confederationCount: 1,
  installedPath: "/packages/brazil-names.ofm",
};

const baseProps = {
  activePackageIds: [],
  isInstallingPackage: false,
  onTogglePackage: vi.fn(),
  onInstallPackage: vi.fn(),
  onUninstallPackage: vi.fn(),
  onNext: vi.fn(),
  onBack: vi.fn(),
  onClose: vi.fn(),
};

/** The card is a button named after the package — the accessible handle a
 *  player actually uses, so tests reach for it the same way. */
function cardFor(pkg: PackageInfo): HTMLElement {
  return screen.getByRole("button", { name: new RegExp(pkg.name) });
}

describe("PackageBuildStep package card", () => {
  /** Given an installation in progress, when the action is disabled, then its label stays readable. */
  it("keeps the installation progress label at full opacity", () => {
    render(<PackageBuildStep {...baseProps} installedPackages={[namePack]} isInstallingPackage />);
    const button = screen.getByRole("button", { name: "worldSelect.installingPackage" });
    expect(button).toBeDisabled();
    expect(button.className).not.toContain("opacity-");
    expect(button).toHaveClass("disabled:cursor-wait");
  });

  // Name pools are a first-class entity type that stacks per key across
  // packages, so "does my stack bring name pools at all?" is a real question.
  // Before this, two packages differing only in that one ships 40 name pools
  // and the other none looked identical here.
  it("shows the name pool, country and confederation counts", () => {
    render(<PackageBuildStep {...baseProps} installedPackages={[namePack]} />);

    const card = cardFor(namePack);
    expect(card).toHaveTextContent("worldSelect.namePools:40");
    expect(card).toHaveTextContent("worldSelect.countries:3");
    expect(card).toHaveTextContent("worldSelect.confederations:1");
  });

  it("still shows the team, player and competition counts", () => {
    render(<PackageBuildStep {...baseProps} installedPackages={[namePack]} />);

    const card = cardFor(namePack);
    expect(card).toHaveTextContent("worldSelect.teams:0");
    expect(card).toHaveTextContent("worldSelect.players:0");
    expect(card).toHaveTextContent("worldSelect.competitions:0");
  });

  // The other half of the conditional: a plain club database should not carry
  // three "0" badges it never had before. Without this the suppression branch
  // was written but never exercised.
  it("hides the three new counts when the package supplies none", () => {
    const clubsOnly: PackageInfo = {
      ...namePack,
      id: "clubs-only",
      name: "Clubs Only",
      teamCount: 20,
      playerCount: 480,
      competitionCount: 1,
      namePoolCount: 0,
      countryCount: 0,
      confederationCount: 0,
    };

    render(<PackageBuildStep {...baseProps} installedPackages={[clubsOnly]} />);

    const card = cardFor(clubsOnly);
    expect(card).toHaveTextContent("worldSelect.teams:20");
    expect(card).not.toHaveTextContent("worldSelect.namePools");
    expect(card).not.toHaveTextContent("worldSelect.countries");
    expect(card).not.toHaveTextContent("worldSelect.confederations");
  });
});

describe("PackageBuildStep close control", () => {
  /**
   * Given the career wizard's package step, whose close control is an icon alone
   * When it is looked up by what a screen reader announces
   * Then it is named (the translated "Close") and shows a focus ring.
   */
  it("names its close control and gives it a focus ring", () => {
    render(<PackageBuildStep {...baseProps} installedPackages={[namePack]} />);

    expect(screen.getByRole("button", { name: "common.close" })).toHaveClass(
      "focus-visible:ring-focus",
    );
  });
});

/** Given two databases, when one is active, then only its square carries a contrast mark. */
it("marks the active package without recolouring the package details", () => {
  const other = { ...namePack, id: "other", name: "Other clubs" };
  render(
    <PackageBuildStep
      {...baseProps}
      installedPackages={[other, namePack]}
      activePackageIds={[namePack.id]}
    />,
  );
  const selected = screen.getByRole("button", { name: /Brazilian Name Pools/, pressed: true });
  const idle = screen.getByRole("button", { name: /Other clubs/, pressed: false });
  expect(selected.firstElementChild).toHaveClass("forced-colors:bg-[Highlight]");
  expect(idle.firstElementChild).not.toHaveClass("forced-colors:bg-[Highlight]");
  expect(selected.firstElementChild?.firstElementChild).toHaveClass(
    "forced-colors:bg-[HighlightText]",
  );
});
