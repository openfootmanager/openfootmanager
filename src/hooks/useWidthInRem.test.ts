import { act, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useWidthInRem } from "./useWidthInRem";

describe("useWidthInRem", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    document.documentElement.style.fontSize = "";
  });

  /**
   * Given an element 1000px wide, observed for resizes, at the extra-large scale's 20px root
   * When it is measured, and then it grows to 1210px
   * Then it is 50rem wide, and then 60: whole rem of the root's size.
   */
  it("follows the element's width in the root's rem", () => {
    let report = () => {};
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(callback: () => void) {
          report = callback;
        }
        observe(): void {}
        disconnect(): void {}
      },
    );
    document.documentElement.style.fontSize = "20px";
    const element = document.createElement("div");
    let width = 1000;
    element.getBoundingClientRect = () => ({ width }) as DOMRect;
    const ref = { current: element };

    const { result } = renderHook(() => useWidthInRem(ref));
    expect(result.current).toBe(50);

    width = 1210;
    act(() => report());
    expect(result.current).toBe(60);
  });

  /** Given a browser that can't observe sizes, then there is no width to lay out for. */
  it("answers null where nothing can be measured", () => {
    vi.stubGlobal("ResizeObserver", undefined);
    const ref = { current: document.createElement("div") };
    expect(renderHook(() => useWidthInRem(ref)).result.current).toBeNull();
  });
});
