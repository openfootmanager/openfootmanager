import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { installScrollGeometry } from "../../../test-utils/scrollGeometry";

import { StaffTab } from "./StaffTab";
import { emptyStaff, emptyTeam } from "./helpers";
import type { StaffDef, TeamDef } from "./types";

// jsdom lays nothing out: the fixture gives the scroller a viewport and puts the list below a toolbar,
// moving the list's top with the scroll as a browser does, so a scroll test can fail.
const LIST_OFFSET = 120;
let restoreGeometry: () => void;
beforeEach(() => {
  restoreGeometry = installScrollGeometry({ viewportHeight: 640, listOffset: LIST_OFFSET });
});
afterEach(() => restoreGeometry());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: string | Record<string, string | number>) => {
      if (opts && typeof opts === "object") {
        const parts = Object.entries(opts)
          .filter(([name]) => name !== "defaultValue")
          .map(([name, value]) => `${name}=${value}`);
        return parts.length > 0 ? `${key} ${parts.join(" ")}` : key;
      }
      return typeof opts === "string" ? opts : key;
    },
    i18n: { language: "en" },
  }),
}));

function staffList(
  count: number,
  overrides: (i: number) => Partial<StaffDef> = () => ({}),
): StaffDef[] {
  return Array.from({ length: count }, (_, i) => ({
    ...emptyStaff(),
    id: `s${i}`,
    firstName: "Staff",
    lastName: `${i}`,
    ...overrides(i),
  }));
}

function renderTab(props: Partial<React.ComponentProps<typeof StaffTab>> = {}) {
  const onEdit = vi.fn();
  render(
    <div data-testid="scroller" data-scroll-container="">
      <StaffTab
        staff={staffList(500)}
        onAdd={() => {}}
        onEdit={onEdit}
        onDelete={() => {}}
        {...props}
      />
    </div>,
  );
  return { onEdit };
}

function editButtons() {
  return screen.queryAllByRole("button", { name: "worldEditor.editStaff" });
}

describe("StaffTab", () => {
  it("renders a window of rows rather than every staff member", () => {
    renderTab();

    expect(editButtons().length).toBeGreaterThan(5);
    expect(editButtons().length).toBeLessThan(40);
    expect(screen.getByText("common.nResults count=500")).toBeInTheDocument();
  });

  it("still addresses a row it scrolled to by its index in the whole list", async () => {
    const { onEdit } = renderTab();
    const scroller = screen.getByTestId("scroller");

    scroller.scrollTop = LIST_OFFSET + 300 * 72;
    fireEvent.scroll(scroller);
    await waitFor(() => expect(screen.getByText("Staff 300")).toBeInTheDocument());
    const row = screen.getByText("Staff 300").closest('[role="listitem"]') as HTMLElement;
    fireEvent.click(row.querySelector('[title="worldEditor.editStaff"]') as HTMLElement);

    expect(onEdit).toHaveBeenCalledWith(300);
  });

  it("says so when a search matches nothing, instead of going blank", () => {
    renderTab();

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchStaff" }), {
      target: { value: "nobody" },
    });

    expect(editButtons()).toHaveLength(0);
    expect(screen.getByText("common.noResults")).toBeInTheDocument();
  });

  it("names a staff member's club rather than printing its id", () => {
    const teams: TeamDef[] = [{ ...emptyTeam(), id: "nsfc", name: "Northshire FC" }];
    renderTab({ staff: staffList(1, () => ({ club: "nsfc" })), teams });

    expect(screen.getByText(/Northshire FC/)).toBeInTheDocument();
  });

  it("finds a staff member by the club name shown in the row", () => {
    const teams: TeamDef[] = [{ ...emptyTeam(), id: "nsfc", name: "Northshire FC" }];
    const { onEdit } = renderTab({
      staff: staffList(3, (i) => (i === 2 ? { club: "nsfc" } : {})),
      teams,
    });

    fireEvent.change(screen.getByRole("textbox", { name: "worldEditor.searchStaff" }), {
      target: { value: "northshire" },
    });
    fireEvent.click(editButtons()[0]);

    expect(onEdit).toHaveBeenCalledWith(2);
  });

  /** Given two staff members with the same id, when the search switches between them, then each gets its own row. */
  it("keeps duplicate ids distinct when a search swaps the visible record", () => {
    renderTab({ staff: staffList(2, () => ({ id: "shared" })) });
    const search = screen.getByRole("textbox", { name: "worldEditor.searchStaff" });
    fireEvent.change(search, { target: { value: "Staff 0" } });
    const first = screen.getByText("Staff 0").closest('[role="listitem"]');
    expect(first).not.toBeNull();

    fireEvent.change(search, { target: { value: "Staff 1" } });
    expect(screen.getByText("Staff 1").closest('[role="listitem"]')).not.toBe(first);
  });
});
