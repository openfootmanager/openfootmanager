import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { WorldEditorLayout } from "./WorldEditorLayout";

/** The column that holds the list. jsdom lays nothing out, so the widths are read as classes. */
function listColumn(wideList?: boolean) {
  render(
    <WorldEditorLayout
      topBar={null}
      sidebar={null}
      formPanel={null}
      wideList={wideList}
      listPanel={<p>list</p>}
    />,
  );
  return screen.getByText("list").parentElement as HTMLElement;
}

describe("WorldEditorLayout", () => {
  /**
   * Given a section whose list is a table
   * When the window has room for the table beside a full form
   * Then the list column widens, and is the usual width otherwise.
   */
  it("widens a table's list where there is room", () => {
    expect(listColumn(true)).toHaveClass("w-72", "@min-[77rem]:w-[30rem]");
  });

  /**
   * Given any other section
   * When it is drawn
   * Then its list keeps the usual width at every window size.
   */
  it("keeps every other list at its width", () => {
    const column = listColumn();

    expect(column).toHaveClass("w-72");
    expect(column.className).not.toContain("w-[30rem]");
  });

  /**
   * Given a form that puts its preview card below itself in a narrow column
   * When the layout is drawn
   * Then the form column is the container it measures, not the whole window.
   */
  it("makes the form column the container its form measures", () => {
    render(
      <WorldEditorLayout topBar={null} sidebar={null} listPanel={null} formPanel={<p>form</p>} />,
    );

    expect(screen.getByText("form").parentElement).toHaveClass("@container");
  });
});
