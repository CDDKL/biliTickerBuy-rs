import { describe, expect, it } from "vite-plus/test";
import { beijingNow, validateStartTime, yuan } from "./format.ts";

describe("format", () => {
  it("formats fen as yuan", () => {
    expect(yuan(11000)).toBe("￥110");
    expect(yuan(990)).toBe("￥9.9");
    expect(yuan(1)).toBe("￥0.01");
  });
  it("validates start time", () => {
    expect(validateStartTime("")).toBeNull();
    expect(validateStartTime("2026-08-30 17:00:00")).toBeNull();
    expect(validateStartTime("2026-08-30T17:00:00")).toBeNull();
    expect(validateStartTime("2026/08/30 17:00")).toMatch(/格式/);
    expect(validateStartTime("2026-02-30 17:00:00")).toBe("无效的日期时间");
    expect(validateStartTime("2026-01-01 24:00:00")).toBe("无效的日期时间");
  });
  it("renders Beijing time regardless of local zone", () => {
    expect(beijingNow(0, Date.UTC(2026, 7, 30, 9, 0, 0))).toBe("2026-08-30 17:00:00");
    expect(beijingNow(10, Date.UTC(2026, 7, 30, 9, 0, 0))).toBe("2026-08-30 17:00:10");
  });
});
