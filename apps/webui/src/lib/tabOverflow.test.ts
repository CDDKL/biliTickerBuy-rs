import { describe, expect, it } from "vite-plus/test";
import { countVisibleTabs } from "./tabOverflow.ts";

describe("countVisibleTabs", () => {
  it("keeps every tab when they all fit without an overflow trigger", () => {
    expect(countVisibleTabs([100, 80, 120], 300, 72, 4)).toBe(3);
    expect(countVisibleTabs([100, 80, 120], 300, 0)).toBe(3);
  });

  it("reserves room for the overflow trigger and collapses trailing tabs", () => {
    expect(countVisibleTabs([100, 100, 100], 250, 70, 4)).toBe(1);
    expect(countVisibleTabs([100, 100, 100], 290, 70, 4)).toBe(2);
  });

  it("collapses all tabs when even the first one cannot fit", () => {
    expect(countVisibleTabs([120, 90], 150, 70, 4)).toBe(0);
    expect(countVisibleTabs([], 150, 70, 4)).toBe(0);
  });
});
