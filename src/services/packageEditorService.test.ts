import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import {
  createWorldProject,
  defaultArchiveName,
  getWorldsLibrary,
  previewParticipantCount,
  savePackageProject,
  suggestPackageId,
  validatePackageProject,
} from "./packageEditorService";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

/** Given an unsaved patch selector, when previewed, then it replaces the old
 * definition and preserves the unknown count returned without its base. */
it("previews the current draft in its competition field", async () => {
  const draft = {
    id: "cup",
    name: "Cup",
    type: "Cup",
    scope: "Domestic",
    priority: 0,
    format: { kind: "Knockout" },
    participants: { selector: { kind: "topByReputation", country: "ENG", count: 8 } },
  } as const;
  const other = { ...draft, id: "other" };
  const field = {
    packageType: "patch",
    teams: [],
    countries: [],
    confederations: [],
    competitions: [other, { ...draft, id: "old" }],
  };
  invokeMock.mockResolvedValueOnce(null);
  await expect(previewParticipantCount(field, draft, 1)).resolves.toBeNull();
  expect(invokeMock).toHaveBeenCalledWith("preview_participant_count", {
    ...field,
    id: "cup",
    competitions: [other, draft],
  });
  expect(field.competitions[1].id).toBe("old");
});

/** Given an incomplete draft, when the request fails, then no estimate is invented. */
it("propagates a participant preview failure", async () => {
  const field = {
    packageType: "database",
    teams: [],
    countries: [],
    confederations: [],
    competitions: [],
  };
  invokeMock.mockRejectedValueOnce("be.error.package.invalidEntity");
  await expect(
    previewParticipantCount(
      field,
      {
        id: "",
        name: "",
        type: "League",
        scope: "Domestic",
        priority: 0,
        format: { kind: "LeagueTable" },
        participants: {},
      },
      null,
    ),
  ).rejects.toBe("be.error.package.invalidEntity");
});

/** Given a manual id and sample choices, when creating a world, then
 * the backend receives just the authored fields and the chosen folder. */
it("leaves new world defaults to the backend", async () => {
  const meta = {
    id: "tokyo",
    name: "東京",
    author: "Sam",
    description: "Season",
    defaultFollowedCompetitions: ["cup"],
  };
  invokeMock.mockResolvedValueOnce("/world-editor/tokyo");
  await expect(createWorldProject(meta)).resolves.toBe("/world-editor/tokyo");
  expect(invokeMock).toHaveBeenCalledWith("create_world_project", { slug: "tokyo", meta });
});

/** Given an unsafe id, when preparing the dialog, then the backend chooses the filename. */
it("requests a safe archive name for the unmodified id", async () => {
  invokeMock.mockResolvedValueOnce("package.ofm");
  await expect(defaultArchiveName("../escape")).resolves.toBe("package.ofm");
  expect(invokeMock).toHaveBeenCalledWith("default_archive_name", { id: "../escape" });
});

/** Given a failed filename request, when preparing the dialog, then no unchecked name is returned. */
it("propagates an archive name request failure", async () => {
  invokeMock.mockRejectedValueOnce("be.error.invalidPath");
  await expect(defaultArchiveName("../escape")).rejects.toBe("be.error.invalidPath");
});

/** Given a display name, when asking for an id, then only the backend transforms it. */
it("requests an id using only the original name", async () => {
  invokeMock.mockResolvedValueOnce("s-o-fc");
  await expect(suggestPackageId("São.FC")).resolves.toBe("s-o-fc");
  expect(invokeMock).toHaveBeenCalledWith("suggest_package_id", { name: "São.FC" });
});

/** Given a failed request, when the editor asks for an id, then the failure reaches the form. */
it("propagates an id suggestion request failure", async () => {
  const failure = new Error("Connection closed");
  invokeMock.mockRejectedValueOnce(failure);
  await expect(suggestPackageId("Club")).rejects.toBe(failure);
});

/** Given recent paths, when the library is requested, then the IPC receives every path. */
it("passes recent paths to the worlds library command", async () => {
  invokeMock.mockReset();
  invokeMock.mockResolvedValue({ projects: [], installed: [] });
  await getWorldsLibrary(["/a", "/b"]);
  expect(invokeMock).toHaveBeenCalledWith("get_worlds_library", { paths: ["/a", "/b"] });
});

/** Given the library command fails, when it is requested, then the error reaches the caller. */
it("propagates a worlds library error", async () => {
  invokeMock.mockReset();
  invokeMock.mockRejectedValue("be.error.invalidPath");
  await expect(getWorldsLibrary(["/a"])).rejects.toBe("be.error.invalidPath");
});

describe("validatePackageProject", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    localStorage.clear();
  });

  /** Given stored recents, when Validate returns, then the caller owns the only persistence update. */
  it("does not write recent projects while fetching validation", async () => {
    localStorage.setItem(
      "worldEditor.recentProjects",
      JSON.stringify([{ path: "/p", name: "P", openedAt: "old" }]),
    );
    const write = vi.spyOn(Storage.prototype, "setItem");
    invokeMock.mockResolvedValue({ issues: [], warnings: [] });
    try {
      await validatePackageProject("/p");
      expect(write).not.toHaveBeenCalled();
    } finally {
      write.mockRestore();
    }
  });

  /** Given diagnostics omit warnings, when Validate returns, then its issues still reach the caller. */
  it("returns diagnostics when warnings are absent", async () => {
    invokeMock.mockResolvedValue({ issues: [{ code: "x" }] });
    await expect(validatePackageProject("/p")).resolves.toEqual({
      issues: [{ code: "x" }],
      warnings: [],
    });
  });

  /** Given storage cannot be read, when Validate succeeds, then its findings still reach the editor. */
  it("returns findings when recent-project storage is unavailable", async () => {
    const read = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("storage unavailable");
    });
    invokeMock.mockResolvedValue({ issues: [], warnings: [] });
    try {
      await expect(validatePackageProject("/p")).resolves.toEqual({ issues: [], warnings: [] });
    } finally {
      read.mockRestore();
    }
  });

  /** Given stored JSON is not a list, when Validate succeeds, then its findings still reach the editor. */
  it("returns findings when recent-project storage is not a list", async () => {
    localStorage.setItem("worldEditor.recentProjects", "{}");
    invokeMock.mockResolvedValue({ issues: [], warnings: [] });
    await expect(validatePackageProject("/p")).resolves.toEqual({ issues: [], warnings: [] });
  });

  /**
   * Given a project folder
   * When the editor validates it
   * Then it asks the diagnostics-only command, never the one that returns every entity
   */
  it("asks for diagnostics only", async () => {
    invokeMock.mockResolvedValue({ issues: [], warnings: [] });

    await validatePackageProject("/projects/demo");

    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith("validate_package_project", { dir: "/projects/demo" });
  });

  /**
   * Given the backend reports an issue and a warning
   * When the editor validates
   * Then both reach the caller unchanged, with their params
   */
  it("returns the issues and warnings the backend reported", async () => {
    const issue = {
      code: "be.error.package.duplicateId",
      file: "teams/teams.json",
      params: { id: "fc-a" },
    };
    const warning = {
      code: "be.warning.package.countryWithoutRegion",
      file: "countries/qq.json",
      params: {},
    };
    invokeMock.mockResolvedValue({ issues: [issue], warnings: [warning] });

    await expect(validatePackageProject("/p")).resolves.toEqual({
      issues: [issue],
      warnings: [warning],
    });
  });

  /**
   * Given the backend refuses the folder
   * When the editor validates
   * Then the translation-key error propagates for the caller to show
   */
  it("propagates a refusal", async () => {
    invokeMock.mockImplementation(() => Promise.reject("be.error.package.notAProjectDirectory"));

    let refusal: unknown;
    try {
      await validatePackageProject("/nope");
    } catch (error) {
      refusal = error;
    }

    expect(refusal).toBe("be.error.package.notAProjectDirectory");
  });

  /**
   * Given the save request is typed against the package's real collections
   * When a collection has the wrong type or a key does not exist
   * Then it does not compile: the request is a typed DTO, whatever the caller names
   */
  it("rejects a collection of the wrong type and an unknown collection at compile time", () => {
    const neverCalled = () => {
      // @ts-expect-error teams is a list of clubs, not a number
      void savePackageProject({ dir: "/p", collections: { teams: 42 } });
      // @ts-expect-error there is no `team` collection
      void savePackageProject({ dir: "/p", collections: { team: [] } });
      void savePackageProject({ dir: "/p", collections: { teams: [] } });
    };
    expect(typeof neverCalled).toBe("function");
  });
});
