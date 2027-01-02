import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { MemoryRouter } from "react-router-dom";

import { WorldEditorHome } from "./WorldEditorHome";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => {} },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params?.name !== undefined ? `${key}:${params.name}` : key,
    i18n: { language: "en" },
  }),
}));

/** As `list_installed_packages` returns it: `installedPath` is the `.ofm` file. */
const INSTALLED = [
  {
    id: "brazil-1962",
    name: "Brazil 1962",
    version: "1.0.0",
    author: "Someone",
    description: "",
    teamCount: 17,
    playerCount: 23,
    competitionCount: 2,
    namePoolCount: 1,
    countryCount: 1,
    confederationCount: 0,
    installedPath: "/home/user/.local/share/openfootmanager/packages/brazil-1962.ofm",
    logoDataUrl: null,
  },
];

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation((cmd: string) =>
    cmd === "get_worlds_library"
      ? Promise.resolve({
          projects: [],
          installed: INSTALLED.map((pkg) => ({
            path: pkg.installedPath,
            name: pkg.name,
            version: pkg.version,
            clubs: pkg.teamCount,
            players: pkg.playerCount,
            countries: pkg.countryCount,
            error: null,
          })),
        })
      : Promise.reject(new Error(cmd)),
  );
});

function renderHome(handlers: {
  onOpenRecent?: (path: string) => void;
  onOpenInstalled?: (path: string) => void;
}) {
  const onOpenRecent = handlers.onOpenRecent ?? vi.fn();
  const onOpenInstalled = handlers.onOpenInstalled ?? vi.fn();
  const onNewPackage = vi.fn();
  render(
    <MemoryRouter>
      <WorldEditorHome
        isBusy={false}
        errorMsg={null}
        recentProjects={[]}
        onNewPackage={onNewPackage}
        onOpenPackageFile={() => {}}
        onOpenPackageFolder={() => {}}
        onOpenRecent={onOpenRecent}
        onOpenInstalled={onOpenInstalled}
      />
    </MemoryRouter>,
  );
  return { onOpenRecent, onOpenInstalled, onNewPackage };
}

/** Given a new world, when its name changes, then only the latest backend id can be submitted. */
it("creates the world with the current suggested id", async () => {
  const { onNewPackage } = renderHome({});
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.home.newWorld" }));
  const name = screen.getByRole("textbox", { name: /worldEditor.worldName/ });
  const create = screen.getByRole("button", { name: "worldEditor.createWorld" });
  invoke.mockResolvedValueOnce("a-b");
  fireEvent.change(name, { target: { value: "A.B" } });
  await screen.findByDisplayValue("a-b");
  invoke.mockResolvedValueOnce("a-b-c");
  fireEvent.change(name, { target: { value: "A.B/C" } });
  expect(create).toBeDisabled();
  await screen.findByDisplayValue("a-b-c");
  expect(invoke).toHaveBeenCalledWith("suggest_package_id", { name: "A.B/C" });
  fireEvent.click(create);
  expect(onNewPackage).toHaveBeenCalledWith(
    { id: "a-b-c", name: "A.B/C", description: "", author: "", defaultFollowedCompetitions: [] },
    null,
  );
});

/** Given a reserved suggestion, when the author edits it and renames the
 * world, then Create keeps the manual id and trims surrounding spaces. */
it("accepts a replacement for a reserved world id", async () => {
  const { onNewPackage } = renderHome({});
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.home.newWorld" }));
  const name = screen.getByRole("textbox", { name: /worldEditor.worldName/ });
  invoke.mockResolvedValueOnce("assets");
  fireEvent.change(name, { target: { value: "Assets" } });
  fireEvent.change(await screen.findByDisplayValue("assets"), { target: { value: " art-pack " } });
  fireEvent.change(name, { target: { value: "Con" } });
  fireEvent.click(screen.getByRole("button", { name: "worldEditor.createWorld" }));
  expect(onNewPackage).toHaveBeenCalledWith(
    expect.objectContaining({ name: "Con", id: "art-pack" }),
    null,
  );
});

/** Given a world name without a slug, when the author supplies an id,
 * then Create uses it and the next new world starts without it. */
it("accepts a manual world id when the name yields no suggestion", async () => {
  const { onNewPackage } = renderHome({});
  const start = () =>
    fireEvent.click(screen.getByRole("button", { name: "worldEditor.home.newWorld" }));
  const create = () => screen.getByRole("button", { name: "worldEditor.createWorld" });
  start();
  invoke.mockResolvedValueOnce("");
  fireEvent.change(screen.getByRole("textbox", { name: /worldEditor.worldName/ }), {
    target: { value: "東京" },
  });
  expect(await screen.findByRole("alert")).toHaveTextContent("worldEditor.idSuggestionFailed");
  expect(create()).toBeDisabled();
  fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.worldId" }), {
    target: { value: "tokyo" },
  });
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  fireEvent.click(create());
  expect(onNewPackage).toHaveBeenCalledWith(
    expect.objectContaining({ name: "東京", id: "tokyo" }),
    null,
  );
  fireEvent.click(screen.getAllByRole("button", { name: "common.back" })[0]);
  start();
  expect(create()).toBeDisabled();
  expect(screen.queryByDisplayValue("tokyo")).not.toBeInTheDocument();
  invoke.mockResolvedValueOnce("next");
  fireEvent.change(screen.getByRole("textbox", { name: /worldEditor.worldName/ }), {
    target: { value: "Next" },
  });
  expect(await screen.findByDisplayValue("next")).toBeInTheDocument();
});

describe("opening an installed package from the editor home", () => {
  it("opens it as an archive, not as a project directory (Edit a copy)", async () => {
    // Reported from real use: "Open in Editor" on an installed package showed
    // an empty editor for a package that loads fine in the game. Installed
    // packages are `.ofm` archives and were being handed to the callback that
    // opens a *directory*, which found no entity files and — because finding
    // nothing is not an error — opened a blank project instead of failing.
    const { onOpenRecent, onOpenInstalled } = renderHome({});

    fireEvent.click(
      await screen.findByRole("button", { name: "worldEditor.home.editCopyNamed:Brazil 1962" }),
    );

    expect(onOpenInstalled).toHaveBeenCalledWith(
      "/home/user/.local/share/openfootmanager/packages/brazil-1962.ofm",
    );
    expect(onOpenRecent).not.toHaveBeenCalled();
  });
});
