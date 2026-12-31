import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { installScrollGeometry } from "../../../test-utils/scrollGeometry";
import { CompetitionForm } from "./CompetitionForm";
import { emptyCompetition, emptyTeam } from "./helpers";
import type { CompetitionDef, TeamDef } from "./types";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../../../hooks/useAssetDataUrl", () => ({
  useAssetDataUrl: () => null,
  evictAssetDataUrl: vi.fn(),
}));
vi.mock("../../../services/packageEditorService", () => ({
  previewParticipantCount: vi.fn().mockResolvedValue(null),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: { defaultValue?: string }) => opts?.defaultValue ?? key,
    i18n: { language: "en" },
  }),
}));

function teams(count: number): TeamDef[] {
  return Array.from({ length: count }, (_, i) => ({
    ...emptyTeam(),
    id: `t${i}`,
    name: `Team ${i}`,
    country: i % 2 === 0 ? "ENG" : "ESP",
  }));
}

function renderForm(options: { teams?: TeamDef[]; explicit?: string[] } = {}) {
  const updateField = vi.fn();
  const editing: CompetitionDef = {
    ...emptyCompetition(),
    participants: { explicit: options.explicit ?? [] },
  };
  render(
    <CompetitionForm
      editing={editing}
      editingIndex={0}
      isBusy={false}
      field={{
        packageType: "database",
        teams: options.teams ?? teams(5),
        countries: [],
        confederations: [],
        competitions: [editing],
      }}
      onBack={() => {}}
      onSave={() => {}}
      updateField={updateField}
      onAssetError={() => {}}
    />,
  );
  return { updateField };
}

const addButton = () => screen.getByRole("button", { name: "worldEditor.addTeam" });
const searchBox = () => screen.getByRole("combobox", { name: "worldEditor.searchTeams" });

describe("CompetitionForm: the explicit participants picker", () => {
  /**
   * Given a competition with explicit participants and five teams
   * When Add team is opened
   * Then every team not already in the competition is offered
   */
  it("offers the teams that are not already participants", () => {
    renderForm({ explicit: ["t1"] });

    fireEvent.click(addButton());

    const offered = screen.getAllByRole("option").map((option) => option.textContent);
    expect(offered).toHaveLength(4);
    expect(screen.queryByRole("option", { name: /Team 1\b/ })).not.toBeInTheDocument();
  });

  /**
   * Given the picker open
   * When a team is picked with the pointer
   * Then it is added to the explicit participants and the picker closes
   */
  it("adds the picked team and closes", () => {
    const { updateField } = renderForm();
    fireEvent.click(addButton());

    fireEvent.mouseDown(screen.getByRole("option", { name: /Team 3/ }));

    expect(updateField).toHaveBeenCalledWith("participants", { explicit: ["t3"] });
    expect(
      screen.queryByRole("combobox", { name: "worldEditor.searchTeams" }),
    ).not.toBeInTheDocument();
  });

  /**
   * Given the picker open
   * When something is typed in the search field
   * Then only the teams whose name contains it (any case) are offered
   */
  it("filters the offered teams by name", () => {
    renderForm();
    fireEvent.click(addButton());

    fireEvent.change(searchBox(), { target: { value: "TEAM 2" } });

    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual([
      expect.stringContaining("Team 2"),
    ]);
  });

  /**
   * Given a search that matches nothing
   * When the list is read
   * Then it says so
   */
  it("says so when nothing matches", () => {
    renderForm();
    fireEvent.click(addButton());

    fireEvent.change(searchBox(), { target: { value: "zzz" } });

    expect(screen.queryAllByRole("option")).toHaveLength(0);
    expect(screen.getByText("menu.noResults")).toBeInTheDocument();
  });

  /**
   * Given every team already a participant
   * When the form is shown
   * Then Add team is disabled
   */
  it("disables Add team when every team is already in", () => {
    renderForm({ teams: teams(2), explicit: ["t0", "t1"] });

    expect(addButton()).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(addButton());
    expect(
      screen.queryByRole("combobox", { name: "worldEditor.searchTeams" }),
    ).not.toBeInTheDocument();
  });

  /**
   * Given exactly one team left to add and the picker open on the keyboard
   * When Enter picks that last team
   * Then focus is on the Add team button, which is still focusable (aria-disabled, not removed from the
   *   tab order): a disabled button would drop the focus the keyboard user just had
   */
  it("keeps focus on a still-focusable Add team after the last team is picked", () => {
    renderForm({ teams: teams(2), explicit: ["t0"] });
    fireEvent.click(addButton());

    fireEvent.keyDown(searchBox(), { key: "Enter" });

    expect(addButton()).not.toBeDisabled();
    expect(addButton()).toHaveFocus();
  });

  /**
   * Given the picker open on the keyboard
   * When ArrowDown then Enter are pressed in the search field
   * Then the second offered team is added
   */
  it("picks with the arrow keys and Enter", () => {
    const { updateField } = renderForm();
    fireEvent.click(addButton());

    fireEvent.keyDown(searchBox(), { key: "ArrowDown" });
    fireEvent.keyDown(searchBox(), { key: "Enter" });

    expect(updateField).toHaveBeenCalledWith("participants", { explicit: ["t1"] });
  });

  /**
   * Given the picker open
   * When Escape is pressed
   * Then it closes and nothing is added
   */
  it("closes on Escape without adding anything", () => {
    const { updateField } = renderForm();
    fireEvent.click(addButton());

    fireEvent.keyDown(searchBox(), { key: "Escape" });

    expect(
      screen.queryByRole("combobox", { name: "worldEditor.searchTeams" }),
    ).not.toBeInTheDocument();
    expect(updateField).not.toHaveBeenCalled();
  });
});

describe("CompetitionForm: the participants picker's design tokens", () => {
  /**
   * Given the picker open
   * When its controls and the active option are read
   * Then the Add team button and the search field carry the standard focus-visible ring, and the active
   *   option uses the interaction-surface role token (not a raw palette colour)
   */
  it("uses the focus ring and the role token for the active option", () => {
    renderForm();
    expect(addButton().className).toContain("focus-visible:ring-focus");
    fireEvent.click(addButton());

    expect(searchBox().className).toContain("focus-visible:ring-focus");
    const active = document.getElementById(
      searchBox().getAttribute("aria-activedescendant") as string,
    );
    expect(active?.className).toContain("bg-hover");
    expect(active?.className).not.toContain("bg-gray-50");
  });
});

describe("CompetitionForm: the participants picker's colours and sizes", () => {
  /**
   * Given the picker open
   * When every element of it is read
   * Then none uses a raw palette colour (gray-, navy-, primary-), a dark: partner or a px type size:
   *   they are role tokens and role sizes, which high-contrast mode and the UI scale can adjust
   */
  it("uses only role tokens and role sizes", () => {
    renderForm();
    fireEvent.click(addButton());

    const root = addButton().parentElement as HTMLElement;
    const classes = [root, ...root.querySelectorAll("*")]
      .map((el) => el.getAttribute("class") ?? "")
      .join(" ");

    expect(classes).not.toMatch(/\b(gray|navy|primary)-\d+/);
    expect(classes).not.toMatch(/\bdark:/);
    expect(classes).not.toMatch(/\btext-(xs|sm)\b/);
  });
});

describe("CompetitionForm: the participants picker's focus, composition and empty results", () => {
  /**
   * Given the picker open with focus in its search field
   * When Escape closes it
   * Then focus returns to the Add team button (the search field is gone; focus must not fall to the page)
   */
  it("returns focus to Add team after Escape", () => {
    renderForm();
    fireEvent.click(addButton());

    fireEvent.keyDown(searchBox(), { key: "Escape" });

    expect(addButton()).toHaveFocus();
  });

  /**
   * Given the picker open
   * When Enter picks the active team
   * Then focus returns to the Add team button
   */
  it("returns focus to Add team after a pick with Enter", () => {
    renderForm();
    fireEvent.click(addButton());

    fireEvent.keyDown(searchBox(), { key: "Enter" });

    expect(addButton()).toHaveFocus();
  });

  /**
   * Given an IME composition in progress
   * When Enter arrives with isComposing set, or keyCode 229
   * Then no team is added
   */
  it("ignores Enter while a composition is in progress", () => {
    const { updateField } = renderForm();
    fireEvent.click(addButton());

    fireEvent.keyDown(searchBox(), { key: "Enter", isComposing: true });
    fireEvent.keyDown(searchBox(), { key: "Enter", keyCode: 229 });

    expect(updateField).not.toHaveBeenCalled();
  });

  /**
   * Given a search that matches nothing
   * When the search field is read
   * Then the listbox it controls is still in the page (empty), and "no results" is announced as status
   */
  it("keeps the listbox its aria-controls names when nothing matches", () => {
    renderForm();
    fireEvent.click(addButton());

    fireEvent.change(searchBox(), { target: { value: "zzz" } });

    const listbox = screen.getByRole("listbox");
    expect(searchBox().getAttribute("aria-controls")).toBe(listbox.id);
    // The form's preview has a status of its own.
    expect(screen.getByText("menu.noResults")).toHaveAttribute("role", "status");
  });
});

describe("CompetitionForm: the participants picker on a very large package", () => {
  // jsdom lays nothing out: the fixture gives the listbox's scroller its 12rem (192 px) height.
  let restoreGeometry: () => void;
  beforeEach(() => {
    restoreGeometry = installScrollGeometry({ viewportHeight: 192 });
  });
  afterEach(() => restoreGeometry());

  /**
   * Given a package of 545 teams (the mega-sized one)
   * When Add team is opened
   * Then a window of options is in the page, not 545, each saying its place in the whole list
   */
  it("renders a window of the teams, not every team", () => {
    renderForm({ teams: teams(545) });

    fireEvent.click(addButton());

    const rendered = screen.getAllByRole("option");
    expect(rendered.length).toBeGreaterThan(5);
    expect(rendered.length).toBeLessThan(30);
    expect(rendered[0]).toHaveAttribute("aria-setsize", "545");
  });

  /**
   * Given the picker open on the first of 545
   * When End is pressed and then Enter
   * Then the last team is in the page, active, and added
   */
  it("reaches the last team with End and adds it", async () => {
    const { updateField } = renderForm({ teams: teams(545) });
    fireEvent.click(addButton());

    fireEvent.keyDown(searchBox(), { key: "End" });
    await waitFor(() => {
      const id = searchBox().getAttribute("aria-activedescendant");
      expect(id ? document.getElementById(id) : null).toHaveTextContent("Team 544");
    });
    fireEvent.keyDown(searchBox(), { key: "Enter" });

    expect(updateField).toHaveBeenCalledWith("participants", { explicit: ["t544"] });
  });
});

/** Given explicit teams, when the search arrow moves, then focus follows without adding a team. */
it("highlights the active team independently of membership", () => {
  renderForm();
  fireEvent.click(addButton());
  fireEvent.keyDown(searchBox(), { key: "ArrowDown" });
  const active = screen.getByRole("option", { name: /Team 1/, selected: false });
  const idle = screen.getByRole("option", { name: /Team 0/, selected: false });
  expect(searchBox()).toHaveAttribute("aria-activedescendant", active.id);
  expect(active).toHaveClass("forced-colors:bg-[Highlight]", "forced-colors:hover:bg-[Highlight]");
  expect(idle).toHaveClass("forced-colors:hover:bg-[ButtonFace]");
  expect(idle).not.toHaveClass("forced-colors:bg-[Highlight]");
});
