import { describe, expect, it, vi } from "vite-plus/test";
import { ApiError, createApi, type TaskDraft } from "./api.ts";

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
    await api.logs({ task: 3, text: "库存", before: 9, limit: 50 });
    expect(f.mock.calls[0]![0]).toBe(
      "/api/project?input=https%3A%2F%2Fshow.bilibili.com%2Fx%3Fid%3D1%26a%3Db&date=2026-10-03",
    );
    expect(f.mock.calls[1]![0]).toBe("/api/configs/a%20b%2Fc.json");
    expect(f.mock.calls[2]![0]).toBe("/api/logs?task=3&text=%E5%BA%93%E5%AD%98&before=9&limit=50");
    expect(api.logStreamUrl(3)).toBe("/api/logs/stream?task=3");
    expect(api.logStreamUrl(3, 42)).toBe("/api/logs/stream?task=3&after=42");
    expect(api.logStreamUrl(undefined, 42)).toBe("/api/logs/stream?after=42");
  });
  it("scopes project queries by account and calls task draft endpoints", async () => {
    const f = fakeFetch(200, { task_ids: [5], task: {} });
    const api = createApi("", f as unknown as typeof fetch);
    const draft: TaskDraft = {
      account_uid: "10001",
      project_input: "77",
      project_id: 77,
      ticket_index: 0,
      buyer_indices: [0],
      address_index: 0,
      buyer: "张三",
      tel: "1",
      time_start: "",
      interval_ms: 300,
      retry_limit: 20,
      notify: true,
      prearm: true,
      use_clash_proxy: false,
    };
    await api.project("77", undefined, "10001");
    await api.createTask(draft);
    await api.updateTask(5, draft);
    await api.startTask(5);
    await api.deleteTask(5);
    await api.taskConfig(5);
    expect(f.mock.calls.map((c) => c[0])).toEqual([
      "/api/project?input=77&uid=10001",
      "/api/tasks",
      "/api/tasks/5",
      "/api/tasks/5/start",
      "/api/tasks/5",
      "/api/tasks/5/config",
    ]);
    expect(f.mock.calls.slice(1).map((c) => c[1]?.method)).toEqual([
      "POST",
      "PUT",
      "POST",
      "DELETE",
      "GET",
    ]);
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
