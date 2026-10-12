import { describe, expect, it, vi } from "vite-plus/test";
import { ApiError, createApi } from "./api.ts";

function fakeFetch(status: number, body: unknown) {
  return vi.fn(
    async (_url: string | URL | Request, _init?: RequestInit) =>
      new Response(body === undefined ? "" : JSON.stringify(body), { status }),
  );
}

describe("api client", () => {
  it("sends JSON bodies to /api paths", async () => {
    const f = fakeFetch(200, { task_ids: [1] });
    const api = createApi("http://x", f as unknown as typeof fetch);
    const r = await api.startTasks({
      configs: ["a.json"],
      time_start: "",
      interval_ms: 300,
      notify: true,
      prearm: true,
    });
    expect(r.task_ids).toEqual([1]);
    const [url, init] = f.mock.calls[0]!;
    expect(url).toBe("http://x/api/tasks");
    expect(init?.method).toBe("POST");
    expect(JSON.parse(init?.body as string).configs).toEqual(["a.json"]);
    expect((init!.headers as Record<string, string>)["content-type"]).toBe("application/json");
  });
  it("encodes path and query parameters", async () => {
    const f = fakeFetch(200, {});
    const api = createApi("", f as unknown as typeof fetch);
    await api.project("https://show.bilibili.com/x?id=1&a=b", "2026-10-03");
    await api.deleteConfig("a b/c.json");
    expect(f.mock.calls[0]![0]).toBe(
      "/api/project?input=https%3A%2F%2Fshow.bilibili.com%2Fx%3Fid%3D1%26a%3Db&date=2026-10-03",
    );
    expect(f.mock.calls[1]![0]).toBe("/api/configs/a%20b%2Fc.json");
    expect(api.logStreamUrl(3)).toBe("/api/logs/stream?task=3");
  });
  it("surfaces server error messages", async () => {
    const api = createApi(
      "",
      fakeFetch(400, { error: "请至少选择一个配置" }) as unknown as typeof fetch,
    );
    await expect(api.tasks()).rejects.toEqual(new ApiError(400, "请至少选择一个配置"));
    const api2 = createApi("", fakeFetch(502, undefined) as unknown as typeof fetch);
    await expect(api2.health()).rejects.toThrow("HTTP 502");
  });
});
