import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import WorldEditor from "./WorldEditor";
import { i18nReady } from "../i18n";
import { ThemeContext } from "../context/ThemeContext";
import { emptyMeta, emptyNamesDefinition } from "../components/menu/PackageEditor/helpers";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
  save: vi.fn(async () => "/tmp/out.ofm"),
}));
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

const path = "/projects/old-world";
const recentKey = "worldEditor.recentProjects";
const diagnostic = { code: "test.finding", file: "world.json", params: {} };

afterEach(() => {
  localStorage.clear();
  vi.restoreAllMocks();
});

function recentProject(validationError?: string) {
  localStorage.setItem(recentKey, JSON.stringify([{ path, name: "Old world", openedAt: "old" }]));
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === "list_installed_packages") return [];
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
        meta: { ...emptyMeta(), name: "Old world" },
        confederations: [],
        countries: [],
        teams: [],
        players: [],
        staff: [],
        names: emptyNamesDefinition(),
        competitions: [],
        issues: [],
        warnings: [],
      };
    }
    if (command === "save_package_project") return { saved: [], filesWritten: 0 };
    if (command === "validate_package_project") {
      if (validationError) throw validationError;
      return { issues: [diagnostic, diagnostic], warnings: [diagnostic] };
    }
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

/** Given a project that became unreadable, when validation fails, then the translated hint accompanies the error. */
it("shows the spelling hint when validation refuses a project", async () => {
  await i18nReady;
  const page = recentProject(
    "be.error.package.invalidEntity?schema=country&detail=missing%20field%20name&file=z.json&field=nmae&suggestion=name&entities=1",
  );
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
  const order: string[] = [];
  vi.mocked(invoke).mockImplementation(async (command) => {
    order.push(command);
    if (command === "list_installed_packages") return [];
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
        meta: { ...emptyMeta(), name: "Old world" },
        confederations: [],
        countries: [],
        teams: [],
        players: [],
        staff: [],
        names: emptyNamesDefinition(),
        competitions: [],
        issues: [],
        warnings: [],
      };
    }
    if (command === "save_package_project") return { saved: ["meta"], filesWritten: 1 };
    if (command === "validate_package_project") {
      return {
        issues: [],
        warnings: [{ ...diagnostic, code: "be.warning.package.unusedAsset" }],
      };
    }
    if (command === "build_ofm") return undefined;
    throw new Error(`Unexpected command: ${command}`);
  });

  render(
    <ThemeContext.Provider value={{ theme: "light", isDark: false, toggleTheme: () => {} }}>
      <MemoryRouter>
        <WorldEditor />
      </MemoryRouter>
    </ThemeContext.Provider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  await screen.findByRole("button", { name: /worldEditor.validate/ });
  fireEvent.change(screen.getByLabelText("worldEditor.packageName"), {
    target: { value: "Renamed world" },
  });

  order.length = 0;
  fireEvent.click(await screen.findByRole("button", { name: "worldEditor.build" }));

  await waitFor(() => expect(order).toContain("build_ofm"));
  expect(order.indexOf("save_package_project")).toBeGreaterThan(-1);
  expect(order.indexOf("validate_package_project")).toBeGreaterThan(
    order.indexOf("save_package_project"),
  );
  expect(order.indexOf("validate_package_project")).toBeLessThan(order.indexOf("build_ofm"));
  // The refreshed warning is surfaced, not just fetched: the sidebar gains its warnings badge.
  await waitFor(() => expect(screen.getByText("worldEditor.warningsBadge")).toBeInTheDocument());
});

/**
 * Given a project whose diagnostics check fails during Build
 * When Build is clicked
 * Then the export still runs and Build is available again afterwards (#1281)
 */
it("still builds when the diagnostics refresh fails", async () => {
  const order: string[] = [];
  vi.mocked(invoke).mockImplementation(async (command) => {
    order.push(command);
    if (command === "list_installed_packages") return [];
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
        meta: { ...emptyMeta(), name: "Old world" },
        confederations: [],
        countries: [],
        teams: [],
        players: [],
        staff: [],
        names: emptyNamesDefinition(),
        competitions: [],
        issues: [],
        warnings: [],
      };
    }
    if (command === "save_package_project") return { saved: [], filesWritten: 0 };
    if (command === "validate_package_project") throw new Error("diagnostics unavailable");
    if (command === "build_ofm") return undefined;
    throw new Error(`Unexpected command: ${command}`);
  });

  render(
    <ThemeContext.Provider value={{ theme: "light", isDark: false, toggleTheme: () => {} }}>
      <MemoryRouter>
        <WorldEditor />
      </MemoryRouter>
    </ThemeContext.Provider>,
  );
  fireEvent.click(await screen.findByRole("button", { name: /worldEditor.home.openNamed/ }));
  await screen.findByRole("button", { name: /worldEditor.validate/ });

  fireEvent.click(screen.getByRole("button", { name: "worldEditor.build" }));

  await waitFor(() => expect(order).toContain("build_ofm"));
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "worldEditor.build" })).toBeEnabled(),
  );
});
