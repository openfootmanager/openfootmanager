import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ComponentPropsWithoutRef, ReactNode } from "react";

import { countryName } from "../lib/countries";
import { resetCountryResourcesCache } from "../components/menu/CreateManagerNationalityField";
import type { ManagerProfile } from "../components/menu/types";
import { resolveBackendError } from "../utils/backendI18n";
import MainMenu from "./MainMenu";

const navigateMock = vi.fn();
const setGameActiveMock = vi.fn();
const setGameStateMock = vi.fn();
const showErrorMock = vi.fn();
let latestDatePickerOnChange: ((date: string) => void) | null = null;
const translationState = {
  language: "en",
};

vi.mock("@tauri-apps/api/core", async () => {
  const { FakeChannel } = await import("../test-utils/tauriChannel");
  return { invoke: vi.fn(), Channel: FakeChannel };
});

vi.mock("../lib/errorDialog", () => ({
  showError: (title: string, detail: string) => showErrorMock(title, detail),
}));

const openUrlMock = vi.fn();
vi.mock("@tauri-apps/plugin-opener", () => ({
  openUrl: (...args: unknown[]) => openUrlMock(...args),
}));

// The native file-picker returns whatever the current test stages here.
let dialogOpenResult: string | null = null;
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(async () => dialogOpenResult),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(vi.fn())),
}));

vi.mock("react-router-dom", () => ({
  useNavigate: () => navigateMock,
}));

vi.mock("react-i18next", () => ({
  initReactI18next: {
    type: "3rdParty",
    init: () => {},
  },
  useTranslation: () => ({
    t: (key: string, fallback?: string | Record<string, unknown>) =>
      typeof fallback === "string" ? fallback : key,
    i18n: { language: translationState.language },
  }),
}));

vi.mock("../store/gameStore", () => ({
  useGameStore: (
    selector: (state: {
      setGameActive: typeof setGameActiveMock;
      setGameState: typeof setGameStateMock;
    }) => unknown,
  ) =>
    selector({
      setGameActive: setGameActiveMock,
      setGameState: setGameStateMock,
    }),
}));

vi.mock("../components/ui", async () => ({
  // The real shell: the profile confirmation is a dialog, and its focus and Escape are under test.
  Dialog: (
    await vi.importActual<typeof import("../components/ui/Dialog")>("../components/ui/Dialog")
  ).Dialog,
  Spinner: (
    await vi.importActual<typeof import("../components/ui/Spinner")>("../components/ui/Spinner")
  ).Spinner,
  Button: ({
    children,
    iconRight: _iconRight,
    iconLeft: _iconLeft,
    ...props
  }: ComponentPropsWithoutRef<"button"> & {
    iconRight?: unknown;
    iconLeft?: unknown;
  }) => <button {...props}>{children}</button>,
  ThemeToggle: () => <div data-testid="theme-toggle" />,
  DatePicker: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (date: string) => void;
    error?: boolean;
  }) => {
    latestDatePickerOnChange = onChange;

    return (
      <input
        aria-label="manager-date-of-birth"
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    );
  },
  CountryFlag: ({ code }: { code: string }) => (
    <span data-testid={`country-flag-${code.toLowerCase()}`} />
  ),
  Select: ({
    value,
    onChange,
    children,
    "aria-label": ariaLabel,
  }: {
    value?: string | number | readonly string[];
    onChange?: (event: { target: { value: string } }) => void;
    children?: ReactNode;
    "aria-label"?: string;
  }) => (
    <select
      aria-label={ariaLabel}
      value={value}
      onChange={(event) => onChange?.({ target: { value: event.target.value } })}
    >
      {children}
    </select>
  ),
}));

vi.mock("../components/ui/ThemeToggle", () => ({
  ThemeToggle: () => <div data-testid="theme-toggle" />,
}));

// Tested on their own; here they would only add backend calls these tests do not expect. The
// mock keeps the menu's "careers were copied" callback so a test can fire it.
let announceSavesCopied: (() => void) | undefined;
let startupBusy: boolean | undefined;
vi.mock("../components/menu/StartupPrompts", () => ({
  StartupPrompts: ({ onSavesCopied, busy }: { onSavesCopied?: () => void; busy?: boolean }) => {
    announceSavesCopied = onSavesCopied;
    startupBusy = busy;
    return null;
  },
}));
vi.mock("../components/menu/SavesList", () => ({
  default: ({
    saves,
    unreadFiles,
    onLoad,
    onClose,
  }: {
    saves?: Array<{ id: string; name: string }>;
    unreadFiles?: string[];
    onLoad?: (id: string) => void;
    onClose?: () => void;
  }) => (
    <div data-testid="saves-list">
      <button type="button" onClick={() => onClose?.()}>
        saves-list-close
      </button>
      {(saves ?? []).map((save) => (
        <button key={save.id} type="button" onClick={() => onLoad?.(save.id)}>
          {save.name}
        </button>
      ))}
      {(unreadFiles ?? []).map((file) => (
        <span key={file}>{file}</span>
      ))}
    </div>
  ),
}));

vi.mock("../components/menu/PackageBuildStep", () => ({
  default: ({
    onNext,
    onTogglePackage,
    onInstallPackage,
    installedPackages,
  }: {
    onNext: () => void;
    onTogglePackage: (id: string) => void;
    onInstallPackage: () => void;
    installedPackages: Array<{ id: string }>;
  }) => (
    <div data-testid="package-build-step">
      {installedPackages.map((pkg) => (
        <button key={pkg.id} type="button" onClick={() => onTogglePackage(pkg.id)}>
          {`toggle-${pkg.id}`}
        </button>
      ))}
      <button type="button" onClick={onInstallPackage}>
        install-package
      </button>
      <button type="button" onClick={onNext}>
        package-next
      </button>
    </div>
  ),
}));

vi.mock("../components/menu/WorldSelect", () => ({
  default: ({
    onStart,
    onChangeHistoryDepthYears,
    historyDepthYears,
  }: {
    onStart: () => void;
    onChangeHistoryDepthYears: (value: number) => void;
    historyDepthYears: number;
  }) => (
    <div data-testid="world-select">
      <button type="button" onClick={() => onChangeHistoryDepthYears(24)}>
        {`set-history-depth-24:${historyDepthYears}`}
      </button>
      <button type="button" onClick={onStart}>
        start-world
      </button>
    </div>
  ),
}));

const mockedInvoke = vi.mocked(invoke);

/** What the mocked backend says about a manager's date of birth; a test sets it, as Rust would decide. */
let dobVerdict: (args: { dob: string; startYear: number; startPhase: string }) => string | null =
  () => null;
const MIN_AGE_KEY = "be.error.createManager.minAge";

// The packages step sits between the create form and the generation/world-select
// step. Its internals (installed-package list, stack validation) are covered by
// their own tests; here we shim it to a simple "advance" control so the manager-
// creation flow tests can drive create -> packages -> generation directly.
async function advanceThroughPackages(): Promise<void> {
  fireEvent.click(await screen.findByText("package-next"));
}

async function openCreateManagerForm(): Promise<void> {
  fireEvent.click(screen.getByText("menu.newGame"));
  await screen.findByPlaceholderText("createManager.placeholderFirst");
}

function fillManagerDetails(): void {
  fireEvent.change(screen.getByPlaceholderText("createManager.placeholderFirst"), {
    target: { value: "Ada" },
  });
  fireEvent.change(screen.getByPlaceholderText("createManager.placeholderLast"), {
    target: { value: "Lovelace" },
  });
  fireEvent.change(screen.getByLabelText("manager-date-of-birth"), {
    target: { value: "1980-01-01" },
  });
}

function fillCareerStartDetails(startYear = "2026", startPhase = "seasonStart"): void {
  fireEvent.change(screen.getByLabelText("createManager.startYear"), {
    target: { value: startYear },
  });
  fireEvent.change(screen.getByLabelText("createManager.startPhase"), {
    target: { value: startPhase },
  });
}

async function getNationalityTrigger(): Promise<HTMLButtonElement> {
  let trigger: HTMLButtonElement | null = null;

  await waitFor(() => {
    const fieldContainer = document.getElementById("create-manager-field-nationality");
    const candidate = fieldContainer?.querySelector("div.relative > button:not([disabled])");

    trigger = candidate instanceof HTMLButtonElement ? candidate : null;

    expect(trigger).toBeInstanceOf(HTMLButtonElement);
  });

  if (!trigger) {
    throw new Error("Nationality trigger button not found");
  }

  return trigger;
}

async function selectNationality(language: string, nationalityCode: string): Promise<void> {
  const countryLabel = countryName(nationalityCode, language);

  fireEvent.mouseDown(await getNationalityTrigger());
  fireEvent.mouseDown(await screen.findByText(countryLabel));
}

async function searchAndSelectNationality(
  language: string,
  nationalityCode: string,
  searchText: string,
): Promise<void> {
  const countryLabel = countryName(nationalityCode, language);

  fireEvent.mouseDown(await getNationalityTrigger());
  const searchInput = await screen.findByPlaceholderText("createManager.searchNationalities");
  fireEvent.change(searchInput, {
    target: { value: searchText },
  });
  fireEvent.mouseDown(await screen.findByText(countryLabel));
}

describe("MainMenu", () => {
  beforeEach(() => {
    navigateMock.mockReset();
    setGameActiveMock.mockReset();
    setGameStateMock.mockReset();
    showErrorMock.mockReset();
    openUrlMock.mockReset();
    dialogOpenResult = null;
    localStorage.clear();
    latestDatePickerOnChange = null;
    translationState.language = "en";
    mockedInvoke.mockReset();
    dobVerdict = () => null;
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "list_installed_packages") {
        return [];
      }

      if (command === "validate_manager_dob") {
        return dobVerdict(args as { dob: string; startYear: number; startPhase: string });
      }

      if (command === "start_new_game") {
        return { id: "game-1" };
      }

      if (command === "get_manager_profiles") {
        return [];
      }

      if (command === "save_manager_profile") {
        return {
          id: "profile-1",
          first_name: "Test",
          last_name: "Manager",
          date_of_birth: "1980-01-01",
          nationality: "GB",
          created_at: new Date().toISOString(),
          last_used_at: null,
        };
      }

      if (command === "touch_manager_profile") {
        return true;
      }

      return null;
    });
    // MainMenu defers focus with requestAnimationFrame; defer one microtask so React
    // commits setFormErrors before focus runs (matches real rAF ordering).
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
      queueMicrotask(() => cb(0));
      return 0;
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    // Restore any vi.spyOn (e.g. the console.error spy in the save-load test) so
    // it doesn't silently swallow errors in later cases. Plain vi.fn() mocks are
    // unaffected and are reset in beforeEach.
    vi.restoreAllMocks();
    resetCountryResourcesCache();
  });

  /**
   * Given the create-manager panel has not loaded
   * When the player chooses New Game
   * Then a loading status is announced while the panel arrives.
   */
  it("announces a loading status while the panel loads", () => {
    render(<MainMenu />);

    fireEvent.click(screen.getByText("menu.newGame"));

    expect(screen.getByRole("status")).toHaveTextContent("common.loading");
  });

  /**
   * Given the main menu before the saves list is opened
   * When Load Game starts a pending saves request
   * Then a live region that existed before the list announces the load.
   */
  it("announces the initial saves load through a region that existed before it", async () => {
    let resolveSaves!: (value: unknown) => void;
    mockedInvoke.mockImplementation((command: string) => {
      if (command === "list_installed_packages") {
        return Promise.resolve([]);
      }
      if (command === "get_saves") {
        return new Promise((resolve) => {
          resolveSaves = resolve;
        });
      }
      return Promise.resolve(null);
    });

    render(<MainMenu />);
    const live = document.getElementById("saves-loading-status") as HTMLElement;
    expect(live).not.toBeNull();
    expect(live).toBeEmptyDOMElement();

    fireEvent.click(screen.getByText("menu.loadGame"));

    expect(document.getElementById("saves-loading-status")).toBe(live);
    expect(live).toHaveTextContent("menu.loadingSaves");

    await act(async () => {
      resolveSaves([]);
    });
  });

  it.each(["es", "de", "fr", "it", "pt", "pt-BR"])(
    "stores the nationality as an ISO code and continues the flow in %s",
    async (language: string) => {
      translationState.language = language;

      render(<MainMenu />);

      await openCreateManagerForm();
      fillManagerDetails();
      fillCareerStartDetails("2028", "midSeason");
      await selectNationality(language, "ES");

      const localizedCountryName = countryName("ES", language);
      expect(
        screen.getByRole("button", {
          name: new RegExp(localizedCountryName, "i"),
        }),
      ).toBeInTheDocument();

      fireEvent.click(screen.getByText("createManager.chooseWorld"));

      await advanceThroughPackages();
      expect(await screen.findByTestId("world-select")).toBeInTheDocument();

      fireEvent.click(screen.getByText("start-world"));

      await waitFor(() => {
        expect(mockedInvoke).toHaveBeenCalledWith(
          "start_new_game",
          expect.objectContaining({
            firstName: "Ada",
            lastName: "Lovelace",
            dob: "1980-01-01",
            nationality: "ES",
            startupOptions: expect.objectContaining({
              startYear: 2028,
              startPhase: "midSeason",
              historyDepthYears: 12,
            }),
          }),
        );
      });
      expect(setGameStateMock).toHaveBeenCalledWith({ id: "game-1" });
      expect(navigateMock).toHaveBeenCalledWith("/select-team");
    },
  );

  it("allows changing nationality after the other manager fields are filled", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();

    await selectNationality("en", "ES");
    expect(
      screen.getByRole("button", {
        name: /spain/i,
      }),
    ).toBeInTheDocument();

    await selectNationality("en", "DE");

    expect(
      screen.getByRole("button", {
        name: /germany/i,
      }),
    ).toBeInTheDocument();
  });

  it("allows selecting England instead of legacy GB", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ENG");

    expect(
      screen.getByRole("button", {
        name: /england/i,
      }),
    ).toBeInTheDocument();
  });

  it("preserves nationality when a stale date picker callback fires after selection", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();

    const staleDatePickerOnChange = latestDatePickerOnChange;

    await selectNationality("en", "DE");

    expect(
      screen.getByRole("button", {
        name: /germany/i,
      }),
    ).toBeInTheDocument();

    act(() => {
      staleDatePickerOnChange?.("1980-01-01");
    });

    expect(
      screen.getByRole("button", {
        name: /germany/i,
      }),
    ).toBeInTheDocument();
  });

  it("allows searching localized countries without accents before selecting them", async () => {
    translationState.language = "pt";

    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await searchAndSelectNationality("pt", "AT", "austria");

    expect(
      screen.getByRole("button", {
        name: /áustria/i,
      }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await advanceThroughPackages();

    fireEvent.click(screen.getByText("start-world"));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith(
        "start_new_game",
        expect.objectContaining({
          nationality: "AT",
          startupOptions: expect.objectContaining({
            historyDepthYears: 12,
          }),
        }),
      );
    });
  });

  it("focuses the first invalid field when submitting an empty Create Manager form", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await waitFor(() => {
      expect(screen.getByPlaceholderText("createManager.placeholderFirst")).toHaveFocus();
    });
    expect(screen.queryByTestId("package-build-step")).not.toBeInTheDocument();
  });

  it("focuses the next invalid field in order when earlier fields are valid", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fireEvent.change(screen.getByPlaceholderText("createManager.placeholderFirst"), {
      target: { value: "Ada" },
    });
    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await waitFor(() => {
      expect(screen.getByPlaceholderText("createManager.placeholderLast")).toHaveFocus();
    });
  });

  it("shows min-age feedback for an underage DOB, blocks progression, and focuses the DOB field on submit", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fireEvent.change(screen.getByPlaceholderText("createManager.placeholderFirst"), {
      target: { value: "Ada" },
    });
    fireEvent.change(screen.getByPlaceholderText("createManager.placeholderLast"), {
      target: { value: "Lovelace" },
    });
    fillCareerStartDetails("2026", "seasonStart");
    dobVerdict = () => MIN_AGE_KEY;
    fireEvent.change(screen.getByLabelText("manager-date-of-birth"), {
      target: { value: "2010-06-15" },
    });

    expect(await screen.findByText(resolveBackendError(MIN_AGE_KEY))).toBeInTheDocument();
    expect(mockedInvoke).toHaveBeenCalledWith("validate_manager_dob", {
      dob: "2010-06-15",
      startYear: 2026,
      startPhase: "seasonStart",
    });

    await selectNationality("en", "ES");
    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await waitFor(() => {
      expect(screen.getByLabelText("manager-date-of-birth")).toHaveFocus();
    });
    expect(screen.queryByTestId("package-build-step")).not.toBeInTheDocument();
    expect(screen.queryByTestId("world-select")).not.toBeInTheDocument();
  });

  /**
   * Given a first and last name of 30 letters that JavaScript stores as two units each
   * When the manager is submitted, and then again with one letter more in each name
   * Then the first goes on to the packages, and the second stays with an error under both names.
   */
  it.each([
    { letters: 30, errors: 0 },
    { letters: 31, errors: 2 },
  ])("shows $errors length errors for names of $letters letters", async ({ letters, errors }) => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    fillCareerStartDetails("2028", "midSeason");
    await selectNationality("en", "ES");
    for (const field of ["createManager.placeholderFirst", "createManager.placeholderLast"]) {
      const input = screen.getByPlaceholderText(field);
      // fireEvent types past a maxLength, which a browser does not.
      expect(input).not.toHaveAttribute("maxlength");
      fireEvent.change(input, { target: { value: "𐐀".repeat(letters) } });
    }

    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    if (errors === 0) {
      await advanceThroughPackages();
      expect(await screen.findByTestId("world-select")).toBeInTheDocument();
    }
    expect(screen.queryAllByText("validation.maxLength")).toHaveLength(errors);
  });

  it("allows a manager who is 30 by the selected start year to continue", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fireEvent.change(screen.getByPlaceholderText("createManager.placeholderFirst"), {
      target: { value: "Ada" },
    });
    fireEvent.change(screen.getByPlaceholderText("createManager.placeholderLast"), {
      target: { value: "Lovelace" },
    });
    fireEvent.change(screen.getByLabelText("manager-date-of-birth"), {
      target: { value: "2008-01-01" },
    });
    fillCareerStartDetails("2038", "seasonStart");
    await selectNationality("en", "ES");

    expect(screen.queryByText(resolveBackendError(MIN_AGE_KEY))).not.toBeInTheDocument();

    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await advanceThroughPackages();
    expect(await screen.findByTestId("world-select")).toBeInTheDocument();
  });

  it("uses the selected start phase when evaluating manager age", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fireEvent.change(screen.getByPlaceholderText("createManager.placeholderFirst"), {
      target: { value: "Ada" },
    });
    fireEvent.change(screen.getByPlaceholderText("createManager.placeholderLast"), {
      target: { value: "Lovelace" },
    });
    // Rust decides: this manager turns 30 between the start of the season and mid-season.
    dobVerdict = ({ startPhase }) => (startPhase === "seasonStart" ? MIN_AGE_KEY : null);
    fireEvent.change(screen.getByLabelText("manager-date-of-birth"), {
      target: { value: "2008-08-01" },
    });
    fillCareerStartDetails("2038", "seasonStart");

    expect(await screen.findByText(resolveBackendError(MIN_AGE_KEY))).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("createManager.startPhase"), {
      target: { value: "midSeason" },
    });

    await waitFor(() => {
      expect(screen.queryByText(resolveBackendError(MIN_AGE_KEY))).not.toBeInTheDocument();
    });
    expect(mockedInvoke).toHaveBeenCalledWith("validate_manager_dob", {
      dob: "2008-08-01",
      startYear: 2038,
      startPhase: "midSeason",
    });
  });

  it("blocks progression when the start year is before the floor and focuses the year field", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    fillCareerStartDetails("1899", "seasonStart");
    await selectNationality("en", "ES");

    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await waitFor(() => {
      expect(screen.getByLabelText("createManager.startYear")).toHaveFocus();
    });
    expect(screen.getByText("validation.minStartYear")).toBeInTheDocument();
    expect(screen.queryByTestId("package-build-step")).not.toBeInTheDocument();
  });

  it("allows a historical start year so era world packages can be played", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    // A manager active in 1962 has to have been born in the era too — the
    // minimum-age rule is measured against the career start, not today.
    fireEvent.change(screen.getByLabelText("manager-date-of-birth"), {
      target: { value: "1920-01-01" },
    });
    fillCareerStartDetails("1962", "seasonStart");
    await selectNationality("en", "ES");

    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await waitFor(() => {
      expect(screen.getByTestId("package-build-step")).toBeInTheDocument();
    });
    expect(screen.queryByText("validation.minStartYear")).not.toBeInTheDocument();
  });

  it("passes the activated world package ids when starting a new career", async () => {
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_installed_packages") {
        return [
          {
            id: "premier-league",
            name: "Premier League",
            description: "Imported world",
            packageType: "database",
            teamCount: 20,
            playerCount: 400,
            issues: [],
          },
        ];
      }

      if (command === "start_new_game") {
        return { id: "game-1" };
      }

      return null;
    });

    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ES");

    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    // The packages step loads installed packages; activate one before advancing.
    fireEvent.click(await screen.findByText("toggle-premier-league"));
    await advanceThroughPackages();

    fireEvent.click(screen.getByText("start-world"));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith(
        "start_new_game",
        expect.objectContaining({
          packageIds: ["premier-league"],
        }),
      );
    });

    expect(navigateMock).toHaveBeenCalledWith("/select-team");
  });

  it("installs a world package from a picked .ofm file and makes it activatable", async () => {
    dialogOpenResult = "/tmp/custom-world.ofm";
    let installed = false;
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_installed_packages") {
        return installed
          ? [
              {
                id: "custom-world",
                name: "Custom World",
                description: "",
                packageType: "database",
                teamCount: 8,
                playerCount: 160,
                issues: [],
              },
            ]
          : [];
      }
      if (command === "install_package") {
        installed = true;
        return { id: "custom-world", name: "Custom World", packageType: "database", issues: [] };
      }
      if (command === "start_new_game") {
        return { id: "game-1" };
      }
      return null;
    });

    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ES");
    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    // No packages installed yet, so the file has to be imported first.
    expect(screen.queryByText("toggle-custom-world")).not.toBeInTheDocument();
    fireEvent.click(await screen.findByText("install-package"));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("install_package", {
        path: "/tmp/custom-world.ofm",
      });
    });

    // After install the list reloads and the imported world can be activated.
    fireEvent.click(await screen.findByText("toggle-custom-world"));
    await advanceThroughPackages();
    fireEvent.click(await screen.findByText("start-world"));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith(
        "start_new_game",
        expect.objectContaining({ packageIds: ["custom-world"] }),
      );
    });
  });

  it("does not install anything when the file picker is cancelled", async () => {
    dialogOpenResult = null; // user dismissed the picker
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ES");
    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    fireEvent.click(await screen.findByText("install-package"));

    // Give any (incorrect) install call a chance to fire, then assert none did.
    await waitFor(() => expect(screen.getByTestId("package-build-step")).toBeInTheDocument());
    expect(mockedInvoke).not.toHaveBeenCalledWith("install_package", expect.anything());
  });

  it("surfaces a message when a save fails to load", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});

    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_installed_packages") {
        return [];
      }
      if (command === "get_saves") {
        return [
          {
            id: "save-1",
            name: "My Save",
            manager_name: "Ada Lovelace",
            db_filename: "save-1.db",
            checksum: "abc",
            created_at: "2026-01-01T00:00:00Z",
            last_played_at: "2026-02-01T00:00:00Z",
          },
        ];
      }
      if (command === "load_game") {
        throw "be.error.saveLoad.incompatibleVersion?saveVersion=99&supported=29";
      }
      return null;
    });

    render(<MainMenu />);

    fireEvent.click(screen.getByText("menu.loadGame"));

    const saveButton = await screen.findByText("My Save");
    fireEvent.click(saveButton);

    await waitFor(() => {
      // Title and detail are separate arguments now; the fake `t` returns the key it is
      // given, so these are the two keys the page passes.
      expect(showErrorMock).toHaveBeenCalledWith("errors.title", "menu.loadGameFailed");
    });
    expect(navigateMock).not.toHaveBeenCalledWith("/dashboard");
  });

  /**
   * Given a new career being generated (seconds of world generation)
   * When the main menu's startup questions are rendered meanwhile
   * Then they are told the menu is busy, so no update installs and restarts under the new career.
   */
  it("tells the startup questions the menu is busy while a new career is generated", async () => {
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_installed_packages" || command === "get_manager_profiles") return [];
      if (command === "start_new_game") return new Promise(() => undefined);
      return null;
    });
    render(<MainMenu />);
    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ES");
    fireEvent.click(screen.getByText("createManager.chooseWorld"));
    await advanceThroughPackages();
    expect(startupBusy).toBe(false);

    fireEvent.click(screen.getByText("start-world"));

    await waitFor(() => expect(startupBusy).toBe(true));
  });

  /**
   * Given a saved career loading
   * When the main menu's startup questions are rendered meanwhile
   * Then they are told the menu is busy until the load ends.
   */
  it("tells the startup questions the menu is busy while a save loads", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    let failLoad: (reason: unknown) => void = () => undefined;
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "list_installed_packages") return [];
      if (command === "get_saves") {
        return [
          {
            id: "save-1",
            name: "My Save",
            manager_name: "Ada Lovelace",
            db_filename: "save-1.db",
            checksum: "abc",
            created_at: "2026-01-01T00:00:00Z",
            last_played_at: "2026-02-01T00:00:00Z",
          },
        ];
      }
      if (command === "load_game") {
        return new Promise((_, reject) => {
          failLoad = reject;
        });
      }
      return null;
    });
    render(<MainMenu />);
    expect(startupBusy).toBe(false);

    fireEvent.click(screen.getByText("menu.loadGame"));
    fireEvent.click(await screen.findByText("My Save"));

    await waitFor(() => expect(startupBusy).toBe(true));
    await act(async () =>
      failLoad("be.error.saveLoad.incompatibleVersion?saveVersion=99&supported=29"),
    );
    await waitFor(() => expect(startupBusy).toBe(false));
  });

  it("passes the selected generated history depth when starting a new career", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ES");

    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await advanceThroughPackages();

    fireEvent.click(screen.getByText("set-history-depth-24:12"));
    fireEvent.click(screen.getByText("start-world"));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith(
        "start_new_game",
        expect.objectContaining({
          startupOptions: expect.objectContaining({
            historyDepthYears: 24,
          }),
        }),
      );
    });
  });

  it("persists generated history depth changes to localStorage", async () => {
    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ES");

    fireEvent.click(screen.getByText("createManager.chooseWorld"));

    await advanceThroughPackages();

    expect(localStorage.getItem("ofm-generated-history-depth-years")).toBe("12");

    fireEvent.click(screen.getByText("set-history-depth-24:12"));

    expect(localStorage.getItem("ofm-generated-history-depth-years")).toBe("24");
  });

  it("restores the stored generated history depth preference", async () => {
    localStorage.setItem("ofm-generated-history-depth-years", "24");

    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ES");

    fireEvent.click(screen.getByText("createManager.chooseWorld"));
    await advanceThroughPackages();

    await waitFor(() => {
      expect(screen.getByText("set-history-depth-24:24")).toBeInTheDocument();
    });
  });

  it("falls back to the default generated history depth when storage is invalid", async () => {
    localStorage.setItem("ofm-generated-history-depth-years", "99");

    render(<MainMenu />);

    await openCreateManagerForm();
    fillManagerDetails();
    await selectNationality("en", "ES");

    fireEvent.click(screen.getByText("createManager.chooseWorld"));
    await advanceThroughPackages();

    await waitFor(() => {
      expect(screen.getByText("set-history-depth-24:12")).toBeInTheDocument();
    });
    expect(localStorage.getItem("ofm-generated-history-depth-years")).toBe("12");
  });

  it("opens the Discord invite in the system browser when the Discord link is clicked", async () => {
    render(<MainMenu />);

    const discordButton = await screen.findByRole("button", { name: "menu.openDiscord" });
    fireEvent.click(discordButton);

    expect(openUrlMock).toHaveBeenCalledTimes(1);
    expect(openUrlMock).toHaveBeenCalledWith("https://discord.gg/2CXaesaukT");
  });

  it("opens the GitHub repository in the system browser when the GitHub link is clicked", async () => {
    render(<MainMenu />);

    const githubButton = await screen.findByRole("button", { name: "menu.openGithub" });
    fireEvent.click(githubButton);

    expect(openUrlMock).toHaveBeenCalledTimes(1);
    expect(openUrlMock).toHaveBeenCalledWith("https://github.com/openfootmanager/openfootmanager");
  });

  describe("profile confirm modal", () => {
    const mockProfile: ManagerProfile = {
      id: "profile-1",
      first_name: "Test",
      last_name: "Manager",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      created_at: "2024-01-01T00:00:00.000Z",
      last_used_at: null,
    };

    beforeEach(() => {
      mockedInvoke.mockImplementation(async (command: string) => {
        if (command === "list_installed_packages") return [];
        if (command === "get_manager_profiles") return [mockProfile];
        if (command === "touch_manager_profile") return true;
        if (command === "save_manager_profile") {
          return { ...mockProfile, id: "profile-2", last_used_at: new Date().toISOString() };
        }
        if (command === "update_manager_profile") {
          return { ...mockProfile, first_name: "Modified" };
        }
        if (command === "delete_manager_profile") return true;
        if (command === "start_new_game") return { id: "game-1" };
        return null;
      });
    });

    async function selectAndModify(): Promise<void> {
      render(<MainMenu />);
      await openCreateManagerForm();
      fireEvent.click(await screen.findByText("Test Manager"));
      fireEvent.change(screen.getByPlaceholderText("createManager.placeholderFirst"), {
        target: { value: "Modified" },
      });
    }

    async function openModal(): Promise<void> {
      await selectAndModify();
      fireEvent.click(screen.getByText("createManager.chooseWorld"));
      await screen.findByText("managerProfiles.saveConfirm.title");
    }

    it("shows the confirm modal when the form differs from the loaded profile", async () => {
      await openModal();
      expect(screen.getByText("managerProfiles.saveConfirm.title")).toBeInTheDocument();
    });

    it("update branch: calls update_manager_profile and proceeds to world select", async () => {
      await openModal();
      fireEvent.click(screen.getByText("managerProfiles.saveConfirm.update"));
      await waitFor(() => {
        expect(mockedInvoke).toHaveBeenCalledWith(
          "update_manager_profile",
          expect.objectContaining({ id: "profile-1", firstName: "Modified" }),
        );
      });
      await advanceThroughPackages();
      await waitFor(() => {
        expect(screen.getByTestId("world-select")).toBeInTheDocument();
      });
    });

    it("save-as-new branch: calls save_manager_profile with force and proceeds to world select", async () => {
      await openModal();
      fireEvent.click(screen.getByText("managerProfiles.saveConfirm.saveNew"));
      await advanceThroughPackages();
      await waitFor(() => {
        expect(screen.getByTestId("world-select")).toBeInTheDocument();
      });
      await waitFor(() => {
        expect(mockedInvoke).toHaveBeenCalledWith(
          "save_manager_profile",
          expect.objectContaining({ firstName: "Modified", force: true }),
        );
      });
    });

    it("skip branch: proceeds to world select without saving profile changes", async () => {
      await openModal();
      fireEvent.click(screen.getByText("managerProfiles.saveConfirm.skip"));
      await advanceThroughPackages();
      await waitFor(() => {
        expect(screen.getByTestId("world-select")).toBeInTheDocument();
      });
    });

    it("cancel: dismisses the modal without navigating away from the form", async () => {
      await openModal();
      fireEvent.click(screen.getByText("menu.cancel"));
      await waitFor(() => {
        expect(screen.queryByText("managerProfiles.saveConfirm.title")).not.toBeInTheDocument();
      });
      expect(screen.queryByTestId("world-select")).not.toBeInTheDocument();
    });

    it("deleting the loaded profile clears it and skips the confirm modal on submit", async () => {
      render(<MainMenu />);
      await openCreateManagerForm();
      fireEvent.click(await screen.findByText("Test Manager"));

      fireEvent.click(screen.getByLabelText("menu.delete"));
      fireEvent.click(screen.getByText("menu.delete"));

      await waitFor(() => {
        expect(mockedInvoke).toHaveBeenCalledWith("delete_manager_profile", { id: "profile-1" });
      });

      fireEvent.click(screen.getByText("createManager.chooseWorld"));
      await advanceThroughPackages();

      await waitFor(() => {
        expect(screen.getByTestId("world-select")).toBeInTheDocument();
      });
      expect(screen.queryByText("managerProfiles.saveConfirm.title")).not.toBeInTheDocument();
    });
  });
});

describe("MainMenu routing of an active career", () => {
  const activeGame = (teamId: string | null) => ({
    manager: { first_name: "Ada", last_name: "Lovelace", team_id: teamId },
    extra_translations: {},
    teams: [],
    players: [],
  });

  function backendReports(stage: string | null, teamId: string | null) {
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") return activeGame(teamId);
      if (command === "get_career_stage") {
        if (stage === null) throw "be.error.noActiveGameSession";
        return stage;
      }
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
  }

  beforeEach(() => {
    navigateMock.mockReset();
    showErrorMock.mockReset();
  });

  /**
   * Given an active game whose manager has no club yet
   * When the app opens
   * Then team selection is shown, not a dashboard with nothing to manage
   */
  it("a_clubless_manager_lands_on_team_selection", async () => {
    backendReports("awaitingClub", null);

    render(<MainMenu />);

    await waitFor(() => expect(navigateMock).toHaveBeenCalledWith("/select-team"));
    expect(navigateMock).not.toHaveBeenCalledWith("/dashboard");
  });

  /**
   * Given an active game with a club
   * When the app opens
   * Then the dashboard route is unchanged
   */
  it("a_manager_with_a_club_lands_where_they_did", async () => {
    backendReports("employed", "team-1");

    render(<MainMenu />);

    await waitFor(() => expect(navigateMock).toHaveBeenCalledWith("/dashboard"));
    expect(navigateMock).not.toHaveBeenCalledWith("/select-team");
  });

  /**
   * Given a manager who was sacked mid-career (no club, but not a new career)
   * When the app opens
   * Then the dashboard is shown, where the job offers are
   */
  it("an_unemployed_manager_lands_on_the_dashboard", async () => {
    backendReports("unemployed", null);

    render(<MainMenu />);

    await waitFor(() => expect(navigateMock).toHaveBeenCalledWith("/dashboard"));
    expect(navigateMock).not.toHaveBeenCalledWith("/select-team");
  });

  /**
   * Given the backend cannot say which stage the career is in
   * When the app opens
   * Then the player still reaches the dashboard rather than a dead end
   */
  it("falls_back_to_the_dashboard_when_the_stage_is_unknown", async () => {
    backendReports(null, "team-1");

    render(<MainMenu />);

    await waitFor(() => expect(navigateMock).toHaveBeenCalledWith("/dashboard"));
  });

  /**
   * Given a career abandoned at team selection and saved
   * When it is loaded from the menu
   * Then team selection is shown again, not a broken dashboard
   */
  it("leaving_at_team_selection_resumes_there", async () => {
    let loaded = false;
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") {
        if (!loaded) throw "be.error.noActiveGameSession";
        return activeGame(null);
      }
      if (command === "get_saves") {
        return [
          {
            id: "save-1",
            name: "Abandoned",
            manager_name: "Ada Lovelace",
            db_filename: "save-1.db",
            checksum: "abc",
            created_at: "2026-01-01T00:00:00Z",
            last_played_at: "2026-02-01T00:00:00Z",
          },
        ];
      }
      if (command === "load_game") {
        loaded = true;
        return "Ada Lovelace";
      }
      if (command === "get_career_stage") return "awaitingClub";
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });

    render(<MainMenu />);
    fireEvent.click(screen.getByText("menu.loadGame"));
    fireEvent.click(await screen.findByText("Abandoned"));

    await waitFor(() => expect(navigateMock).toHaveBeenCalledWith("/select-team"));
  });

  /**
   * Given the Load Game list open and empty, because the stable careers had not been copied yet
   * When the copy offer brings careers over
   * Then the list is fetched again and shows them, without leaving and reopening it.
   */
  it("an_open_load_list_shows_careers_copied_from_stable", async () => {
    let copied = false;
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") throw "be.error.noActiveGameSession";
      if (command === "get_saves") {
        return copied
          ? [
              {
                id: "save-1",
                name: "Copied Career",
                manager_name: "Ada Lovelace",
                db_filename: "save-1.db",
                checksum: "abc",
                created_at: "2026-01-01T00:00:00Z",
                last_played_at: "2026-02-01T00:00:00Z",
              },
            ]
          : [];
      }
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
    render(<MainMenu />);
    fireEvent.click(screen.getByText("menu.loadGame"));
    await waitFor(() => expect(mockedInvoke).toHaveBeenCalledWith("get_saves"));
    expect(screen.queryByText("Copied Career")).toBeNull();

    copied = true;
    await act(async () => {
      announceSavesCopied?.();
    });

    expect(await screen.findByText("Copied Career")).toBeVisible();
  });

  /** Given a pending comparison, when Load Game opens, then the live region explains it. */
  it("announces an unfinished comparison without saying the file was unreadable", async () => {
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") throw "be.error.noActiveGameSession";
      if (command === "get_saves") return [{ id: "save-1", name: "Listed" }];
      if (command === "get_unread_save_files") return ["copy.db"];
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
    const { container } = render(<MainMenu />);
    fireEvent.click(screen.getByRole("button", { name: "menu.loadGame" }));

    const status = container.querySelector("#saves-loading-status");
    await waitFor(() => expect(status).toHaveTextContent("menu.uncheckedSaves.one"));
    expect(status).not.toHaveTextContent("menu.unreadSaves");
    expect(mockedInvoke).toHaveBeenCalledWith("get_unread_save_files", { onlyUncompared: true });
  });

  /**
   * Given a listing that could read no save file just now, and names the files it could not
   * When the player opens Load Game
   * Then the list is handed those names to show (SavesList's own tests cover how) (#1640)
   */
  it("a_listing_that_read_nothing_names_the_unread_files", async () => {
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") throw "be.error.noActiveGameSession";
      if (command === "get_saves") return [];
      if (command === "get_unread_save_files") return ["charlie.db"];
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
    render(<MainMenu />);
    fireEvent.click(screen.getByText("menu.loadGame"));

    expect(await screen.findByText("charlie.db")).toBeVisible();
  });

  /**
   * Given a listing that could not read some save files just now
   * When the list has loaded
   * Then the persistent live region announces the notice: it appears only after loading, too
   *      late for a status role of its own to be announced (#1640)
   */
  it("the_load_list_announces_the_unread_files", async () => {
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") throw "be.error.noActiveGameSession";
      if (command === "get_saves") return [];
      if (command === "get_unread_save_files") return ["charlie.db"];
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
    const { container } = render(<MainMenu />);
    fireEvent.click(screen.getByRole("button", { name: "menu.loadGame" }));

    await waitFor(() =>
      expect(container.querySelector("#saves-loading-status")).toHaveTextContent(
        "menu.unreadSaves",
      ),
    );
  });

  /**
   * Given careers that list, and a failure asking which files could not be read
   * When the player opens Load Game
   * Then the careers are listed and no error is shown: the names are extra, not the list
   */
  it("a_failed_unread_query_keeps_the_careers_listed", async () => {
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") throw "be.error.noActiveGameSession";
      if (command === "get_saves") {
        return [{ id: "save-1", name: "Kept Career", db_filename: "save-1.db" }];
      }
      if (command === "get_unread_save_files") throw "be.error.saveManagerUnavailable";
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
    render(<MainMenu />);
    fireEvent.click(screen.getByRole("button", { name: "menu.loadGame" }));

    expect(await screen.findByText("Kept Career")).toBeVisible();
    expect(showErrorMock).not.toHaveBeenCalled();
  });

  /**
   * Given saves that cannot be listed at all (the folder itself cannot be read)
   * When the player opens Load Game
   * Then the menu says so, and does not show an empty list as if there were no careers (#1640)
   */
  it("a_failed_listing_shows_an_error_not_an_empty_list", async () => {
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") throw "be.error.noActiveGameSession";
      if (command === "get_saves") throw "be.error.saveIndex.loadFailed";
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
    render(<MainMenu />);
    fireEvent.click(screen.getByRole("button", { name: "menu.loadGame" }));

    await waitFor(() =>
      expect(showErrorMock).toHaveBeenCalledWith("errors.title", "menu.loadSavesFailed"),
    );
    expect(screen.getByRole("button", { name: "menu.loadGame" })).toBeVisible();
    expect(screen.queryByTestId("saves-list")).toBeNull();
  });

  /**
   * Given a Load Game listing still pending when the player closes the list and opens New Game
   * When that stale listing then fails
   * Then the error is shown, and the player stays on New Game rather than being sent back
   */
  it("a_stale_listing_failure_leaves_the_new_game_form_open", async () => {
    let failListing: (reason: string) => void = () => {};
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") throw "be.error.noActiveGameSession";
      if (command === "get_saves") {
        return new Promise((_, reject) => {
          failListing = reject;
        });
      }
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
    render(<MainMenu />);
    fireEvent.click(screen.getByRole("button", { name: "menu.loadGame" }));
    fireEvent.click(await screen.findByText("saves-list-close"));
    await openCreateManagerForm();

    await act(async () => {
      failListing("be.error.saveIndex.loadFailed");
    });

    expect(showErrorMock).toHaveBeenCalledWith("errors.title", "menu.loadSavesFailed");
    expect(screen.getByPlaceholderText("createManager.placeholderFirst")).toBeVisible();
  });

  /**
   * Given a Load Game listing still pending when the player closes the list and opens it again
   * When the first listing then fails, and the second one lists a career
   * Then the error is shown, and the list stays open with the second listing's career: only the
   *      listing the player is waiting on decides what the menu shows (#1640)
   */
  it("a_stale_listing_failure_leaves_a_reopened_list_open", async () => {
    const listings: Array<{
      resolve: (saves: unknown) => void;
      reject: (reason: string) => void;
    }> = [];
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") throw "be.error.noActiveGameSession";
      if (command === "get_saves") {
        return new Promise((resolve, reject) => {
          listings.push({ resolve, reject });
        });
      }
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      if (command === "get_unread_save_files") return [];
      return null;
    });
    render(<MainMenu />);
    fireEvent.click(screen.getByRole("button", { name: "menu.loadGame" }));
    fireEvent.click(await screen.findByText("saves-list-close"));
    fireEvent.click(screen.getByRole("button", { name: "menu.loadGame" }));
    await waitFor(() => expect(listings).toHaveLength(2));

    await act(async () => {
      listings[0].reject("be.error.saveIndex.loadFailed");
    });
    await act(async () => {
      listings[1].resolve([
        {
          id: "save-1",
          name: "My Save",
          manager_name: "Ada Lovelace",
          db_filename: "save-1.db",
          checksum: "abc",
          created_at: "2026-01-01T00:00:00Z",
          last_played_at: "2026-02-01T00:00:00Z",
        },
      ]);
    });

    expect(showErrorMock).toHaveBeenCalledWith("errors.title", "menu.loadSavesFailed");
    expect(screen.getByTestId("saves-list")).toBeVisible();
    expect(screen.getByRole("button", { name: "My Save" })).toBeVisible();
  });

  /**
   * Given the menu is open with no active game, and an MCP client then creates a clubless career
   * When the backend announces `game-state-changed`
   * Then team selection is shown, from the same stage rule as on load.
   */
  it("an_mcp_created_clubless_career_routes_to_team_selection", async () => {
    let careerCreated = false;
    mockedInvoke.mockReset();
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_active_game") {
        if (!careerCreated) throw "be.error.noActiveGameSession";
        return activeGame(null);
      }
      if (command === "get_career_stage") return "awaitingClub";
      if (command === "get_manager_profiles" || command === "list_installed_packages") return [];
      return null;
    });
    render(<MainMenu />);
    await waitFor(() =>
      expect(listen).toHaveBeenCalledWith("game-state-changed", expect.any(Function)),
    );
    const onGameStateChanged = vi
      .mocked(listen)
      .mock.calls.find(([eventName]) => eventName === "game-state-changed")?.[1];
    expect(navigateMock).not.toHaveBeenCalled();

    careerCreated = true;
    await act(async () => {
      await onGameStateChanged?.({ event: "game-state-changed", id: 1, payload: null });
    });

    expect(navigateMock).toHaveBeenCalledWith("/select-team");
    expect(navigateMock).not.toHaveBeenCalledWith("/dashboard");
  });
});
