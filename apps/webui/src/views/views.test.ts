import { flushPromises, mount } from "@vue/test-utils";
import { beforeEach, describe, expect, it, vi } from "vite-plus/test";

const mocks = vi.hoisted(() => ({
  settings: vi.fn(),
  saveSettings: vi.fn(),
  notifyTest: vi.fn(),
  configs: vi.fn(),
  tasks: vi.fn(),
  time: vi.fn(),
  startTasks: vi.fn(),
  update: vi.fn(),
}));
vi.mock("../lib/api.ts", async (orig) => ({ ...(await orig<object>()), api: mocks }));

import GoTab from "./GoTab.vue";
import ProblemsTab from "./ProblemsTab.vue";
import SettingsTab from "./SettingsTab.vue";
import UpdateTab from "./UpdateTab.vue";

beforeEach(() => vi.clearAllMocks());

describe("ProblemsTab", () => {
  it("lists tips and resource links", () => {
    const w = mount(ProblemsTab);
    expect(w.findAll("li")).toHaveLength(4);
    expect(w.findAll("a").map((a) => a.attributes("href"))).toContain(
      "https://github.com/mikumifa/biliTickerBuy/issues",
    );
  });
});

describe("SettingsTab", () => {
  it("loads, edits and saves settings", async () => {
    mocks.settings.mockResolvedValue({ barkToken: "", notifyRetries: 3 });
    mocks.saveSettings.mockImplementation(async (s: object) => s);
    const w = mount(SettingsTab);
    await flushPromises();
    await w.get('[data-testid="setting-barkToken"]').setValue("BT");
    await w.get('[data-testid="save-settings"]').trigger("click");
    await flushPromises();
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ barkToken: "BT", notifyRetries: 3 }),
    );
    expect(w.text()).toContain("已保存");
  });
  it("shows server errors", async () => {
    mocks.settings.mockRejectedValue(new Error("boom"));
    const w = mount(SettingsTab);
    await flushPromises();
    expect(w.get('[role="alert"]').text()).toBe("boom");
  });
});

describe("GoTab", () => {
  it("blocks bad start time and starts selected configs", async () => {
    mocks.configs.mockResolvedValue([
      {
        name: "a.json",
        detail: "A",
        sale_start: "",
        username: "u",
        identity: "实名：张三（身份证）",
      },
    ]);
    mocks.tasks.mockResolvedValue([]);
    mocks.time.mockResolvedValue({ timeoffset: 0, source: "local" });
    mocks.startTasks.mockResolvedValue({ task_ids: [1] });
    const w = mount(GoTab);
    await flushPromises();
    const start = w.get('[data-testid="start"]');
    expect(start.attributes("disabled")).toBeDefined();
    await w.get('input[type="checkbox"][value="a.json"]').setValue(true);
    await w.get('[data-testid="time-start"]').setValue("tomorrow");
    expect(w.text()).toContain("时间格式应为");
    expect(start.attributes("disabled")).toBeDefined();
    await w.get('[data-testid="time-start"]').setValue("2026-10-01 12:00:00");
    await start.trigger("click");
    await flushPromises();
    expect(mocks.startTasks).toHaveBeenCalledWith(
      expect.objectContaining({
        configs: ["a.json"],
        time_start: "2026-10-01 12:00:00",
        interval_ms: 300,
      }),
    );
  });
});

describe("UpdateTab", () => {
  it("shows up-to-date and new release states", async () => {
    mocks.update.mockResolvedValueOnce({ current: "0.1.0", update: null });
    const w = mount(UpdateTab);
    await w.get('[data-testid="check-update"]').trigger("click");
    await flushPromises();
    expect(w.get('[data-testid="update-result"]').text()).toContain("已是最新版本");
    mocks.update.mockResolvedValueOnce({
      current: "0.1.0",
      update: { tag_name: "v9.0.0", html_url: "u", body: "notes", assets: [] },
    });
    await w.get('[data-testid="check-update"]').trigger("click");
    await flushPromises();
    expect(w.get('[data-testid="update-result"]').text()).toContain("v9.0.0");
  });
});
