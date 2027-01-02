import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";

import type { PackageDiagnostics } from "../services/packageEditorService";
import WorldEditor from "./WorldEditor";
import { i18nReady } from "../i18n";
import { ThemeContext } from "../context/ThemeContext";
import {
  emptyMeta,
  emptyNamesDefinition,
  emptyTeam,
} from "../components/menu/PackageEditor/helpers";
import type { TeamDef } from "../components/menu/PackageEditor/types";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const path = "/projects/old-world";
const recentKey = "worldEditor.recentProjects";
const diagnostic = { code: "test.finding", file: "world.json", params: {} };

afterEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  vi.restoreAllMocks();
});

function recentProject({
  id = "",
  validationError,
  validationResult,
  saved = [],
  teams = [],
}: {
  id?: string;
  validationError?: string;
  validationResult?: PackageDiagnostics;
  saved?: string[];
  teams?: TeamDef[];
} = {}) {
  localStorage.setItem(recentKey, JSON.stringify([{ path, name: "Old world", openedAt: "old" }]));
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "list_installed_packages") return [];
    if (command === "suggest_package_id") return "northshire-mini-league";
    if (command === "create_world_project") return "/projects/northshire-mini-league";
    // The home lists the recent project from the backend's reading of its folder.
    if (command === "get_worlds_library") {
      return {
        projects: [
          {
            path,
            name: "Old world",
            version: null,
            clubs: 1,
            players: 1,
            countries: 1,
            error: null,
          },
        ],
        installed: [],
      };
    }
    if (command === "read_package_project") {
      return {
        meta: { ...emptyMeta(), id, name: "Old world" },
        confederations: [],
        countries: [],
        teams,
        players: [],
        staff: [],
        names: emptyNamesDefinition(),
        competitions: [],
        issues: [],
        warnings: [],
      };
    }
    if (command === "default_archive_name") return "package.ofm";
    if (command === "export_teams_csv" || command === "export_players_csv") return;
    if (command === "save_package_project") return { saved, filesWritten: saved.length };
    if (command === "validate_package_project") {
      if (validationError) throw validationError;
      if (validationResult) return validationResult;
      return { issues: [diagnostic, diagnostic], warnings: [diagnostic] };
    }
    if (command === "build_ofm") return undefined;
    throw new Error(`Unexpected command: ${command}`);
  });

  return () => (
    <ThemeContext.Provider value={{ theme: "light", isDark: false, toggleTheme: () => {} }}>
      <MemoryRouter>
        <WorldEditor />
      </MemoryRouter>
    </ThemeContext.Provider>
  );
}

/** Given a sample world, when its collections are saved, then the sample
 * selection reaches creation and the scaffolded manifest stays untouched. */
it("keeps the new manifest when copying a sample", async () => {
  const page = recentProject();
  render(page());
  fireEvent.click(await screen.findByRole("button", { name: /Northshire Mini League/ }));
  await screen.findByDisplayValue("northshire-mini-league");
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.createWorld" }));
  await screen.findByRole("button", { name: "worldEditor.build" });
  expect(invoke).toHaveBeenCalledWith("create_world_project", {
    slug: "northshire-mini-league",
    meta: expect.objectContaining({ defaultFollowedCompetitions: ["northshire-premier"] }),
  });
  const saveCall = vi.mocked(invoke).mock.calls.find(([name]) => name === "save_package_project");
  expect(saveCall?.[1]).toMatchObject({ request: { teams: expect.any(Array) } });
  expect(saveCall?.[1]).not.toHaveProperty("request.meta");
});

/** Given an invalid draft id, when building, then the save dialog receives the backend default. */
it("uses the checked archive name in the build dialog", async () => {
  const page = recentProject({ id: "../escape" });
  vi.mocked(save).mockResolvedValueOnce(null);
  render(page());
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  fireEvent.click(await screen.findByRole("button", { name: "worldEditor.build" }));
  await waitFor(() => {
    expect(save).toHaveBeenCalledWith(expect.objectContaining({ defaultPath: "package.ofm" }));
  });
  expect(invoke).toHaveBeenCalledWith("default_archive_name", { id: "../escape" });
});

/** Given an unsafe draft id, when exporting either collection, then the
 * dialog uses the checked archive stem with the collection suffix. */
it.each([
  { section: /worldEditor.sectionTeams/, collection: "teams" },
  { section: /worldEditor.sectionPlayers/, collection: "players" },
])("uses the checked archive stem for $collection", async ({ section, collection }) => {
  const page = recentProject({ id: "../escape" });
  vi.mocked(save).mockResolvedValueOnce("/chosen.csv");
  render(page());
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  fireEvent.click(await screen.findByRole("button", { name: section }));
  fireEvent.click(await screen.findByRole("button", { name: "worldEditor.exportCsv" }));
  await waitFor(() => {
    expect(save).toHaveBeenCalledWith(
      expect.objectContaining({ defaultPath: `package-${collection}.csv` }),
    );
  });
  expect(invoke).toHaveBeenCalledWith("default_archive_name", { id: "../escape" });
  await waitFor(() => {
    expect(invoke).toHaveBeenCalledWith(`export_${collection}_csv`, {
      [collection]: [],
      output: "/chosen.csv",
    });
  });
});

/** Given a club whose play style and kit pattern the game does not know, when the author changes its
 * city and saves, then the file keeps both as they were written. */
it("keeps a club's unknown play style and kit pattern when it is edited and saved", async () => {
  const club = { ...emptyTeam(), id: "alpha-fc", name: "Alpha FC", city: "Alpha", country: "ENG" };
  const page = recentProject({
    saved: ["teams"],
    teams: [{ ...club, playStyle: "Pressing", kitPattern: "Checks" }],
  });
  render(page());
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.sectionTeams/ }));
  fireEvent.click(await screen.findByRole("button", { name: "worldEditor.editTeam" }));
  fireEvent.change(await screen.findByRole("textbox", { name: "worldEditor.teamCity" }), {
    target: { value: "Beta" },
  });
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.saveTeam" }));

  await waitFor(() => {
    expect(invoke).toHaveBeenCalledWith("save_package_project", {
      request: expect.objectContaining({
        teams: [
          expect.objectContaining({ city: "Beta", playStyle: "Pressing", kitPattern: "Checks" }),
        ],
      }),
    });
  });
});

/** Given a project that became unreadable, when validation fails, then the translated hint accompanies the error. */
it("shows the spelling hint when validation refuses a project", async () => {
  await i18nReady;
  const page = recentProject({
    validationError:
      "be.error.package.invalidEntity?schema=country&detail=missing%20field%20name&file=z.json&field=nmae&suggestion=name&entities=1",
  });
  render(page());
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.validate/ }));
  const error = await screen.findByRole("alert");
  expect(error).toHaveTextContent("missing field name");
  expect(error).toHaveTextContent('[z.json] A "country" entry is invalid');
  expect(error).toHaveTextContent(/nmae.*Did you mean "name"\? Entries affected: 1/);
});

/** Given an old recent project, when it is validated and reopened, then its findings and check time persist. */
it("remembers validation findings when an old recent project is reopened", async () => {
  const page = recentProject();
  const first = render(page());
  // The home's rows come once the library has answered; the row's button is named for its world
  // (the test's `t` returns the key alone).
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  const validate = await screen.findByRole("button", { name: /worldEditor.validate/ });
  const before = Date.now();
  fireEvent.click(validate);
  await waitFor(() => {
    const records = JSON.parse(localStorage.getItem(recentKey) ?? "[]");
    expect(records[0].lastValidation).toMatchObject({ errors: 2, warnings: 1 });
  });
  const after = Date.now();
  first.unmount();

  const reopened = render(page());
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  await screen.findByRole("button", { name: /worldEditor.validate/ });
  const records = JSON.parse(localStorage.getItem(recentKey) ?? "[]");
  expect(records).toHaveLength(1);
  expect(records[0].path).toBe(path);
  expect(records[0].lastValidation).toEqual({
    errors: 2,
    warnings: 1,
    checkedAt: expect.any(String),
  });
  const checkedAt = Date.parse(records[0].lastValidation.checkedAt);
  expect(checkedAt).toBeGreaterThanOrEqual(before);
  expect(checkedAt).toBeLessThanOrEqual(after);
  reopened.unmount();
});

/**
 * Given an edited project with auto-save off and no warnings, whose saved files now orphan an
 *       asset
 * When Build is clicked without an explicit Validate first
 * Then the change is saved, diagnostics are refreshed from the persisted files, the new warning
 *      is shown, and the build exports in that order (#1281)
 */
it("refreshes diagnostics during Build without blocking the export", async () => {
  localStorage.setItem("worldEditor.autoSave", "false");
  const page = recentProject({
    saved: ["meta"],
    validationResult: {
      issues: [],
      warnings: [
        {
          code: "be.warning.package.unusedAsset",
          file: "assets/old.png",
          params: { asset: "assets/old.png" },
        },
      ],
    },
  });
  vi.mocked(save).mockResolvedValueOnce("/tmp/out.ofm");
  render(page());
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  await screen.findByRole("button", { name: /worldEditor.validate/ });
  fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.packageName" }), {
    target: { value: "Renamed world" },
  });

  vi.mocked(invoke).mockClear();
  fireEvent.click(await screen.findByRole("button", { name: "worldEditor.build" }));

  await waitFor(() => {
    expect(invoke).toHaveBeenCalledWith("build_ofm", { dir: path, output: "/tmp/out.ofm" });
  });
  const order = vi.mocked(invoke).mock.calls.map(([command]) => command);
  expect(order.indexOf("save_package_project")).toBeGreaterThan(-1);
  expect(order.indexOf("validate_package_project")).toBeGreaterThan(
    order.indexOf("save_package_project"),
  );
  expect(order.indexOf("validate_package_project")).toBeLessThan(order.indexOf("build_ofm"));
  await screen.findByRole("button", { name: "worldEditor.warningsBadge", current: "page" });
});

/**
 * Given a project whose diagnostics check fails during Build
 * When Build is clicked
 * Then the export still runs and Build is available again afterwards (#1281)
 */
it("still builds when the diagnostics refresh fails", async () => {
  const page = recentProject({ validationError: "diagnostics unavailable" });
  vi.mocked(save).mockResolvedValueOnce("/tmp/out.ofm");
  render(page());
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  await screen.findByRole("button", { name: /worldEditor.validate/ });

  fireEvent.click(screen.getByRole("button", { name: "worldEditor.build" }));

  await waitFor(() => {
    expect(invoke).toHaveBeenCalledWith("build_ofm", { dir: path, output: "/tmp/out.ofm" });
  });
  const order = vi.mocked(invoke).mock.calls.map(([command]) => command);
  expect(order).toContain("validate_package_project");
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "worldEditor.build" })).toBeEnabled(),
  );
});
