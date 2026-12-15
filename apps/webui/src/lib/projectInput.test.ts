import { describe, expect, it } from "vite-plus/test";
import { extractProjectId, isProjectInputQueryable } from "./projectInput.ts";

describe("projectInput", () => {
  it("extracts numeric ids and supported activity links", () => {
    expect(extractProjectId(" 77 ")).toBe(77);
    expect(
      extractProjectId("https://show.bilibili.com/platform/detail.html?id=1002606&from=pc"),
    ).toBe(1002606);
    expect(
      extractProjectId(
        "https://mall.bilibili.com/neul-next/ticket-renovation/detail.html?bilibiliappTest=&id=1003217",
      ),
    ).toBe(1003217);
    expect(extractProjectId("https://example.com/?project_id=9#x")).toBe(9);
  });

  it("rejects incomplete or unsupported input", () => {
    expect(extractProjectId("")).toBeNull();
    expect(extractProjectId("0")).toBeNull();
    expect(extractProjectId("https://show.bilibili.com/platform/detail.html")).toBeNull();
    expect(extractProjectId("https://example.com/?id=abc")).toBeNull();
    expect(isProjectInputQueryable("not-an-id")).toBe(false);
    expect(isProjectInputQueryable("https://show.bilibili.com/platform/detail.html?id=77")).toBe(
      true,
    );
  });
});
