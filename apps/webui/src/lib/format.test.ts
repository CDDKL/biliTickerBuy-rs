import { describe, expect, it } from "vite-plus/test";
import { beijingNow, maskPhone, validateStartTime, yuan } from "./format.ts";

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
  it("masks phone numbers keeping the first 3 and last 2 digits", () => {
    expect(maskPhone("13912345678")).toBe("139******78");
    expect(maskPhone(" 13912345678 ")).toBe("139******78");
    expect(maskPhone("12345")).toBe("*****");
    expect(maskPhone("")).toBe("");
  });
  it("renders Beijing time regardless of local zone", () => {
    expect(beijingNow(0, Date.UTC(2026, 7, 30, 9, 0, 0))).toBe("2026-08-30 17:00:00");
    expect(beijingNow(10, Date.UTC(2026, 7, 30, 9, 0, 0))).toBe("2026-08-30 17:00:10");
  });
});
