import { useToast } from "@nuxt/ui/composables/useToast";
import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";
import { defineComponent, h, type Component } from "vue";

const mocks = vi.hoisted(() => ({
  authState: vi.fn(),
  qrStart: vi.fn(),
  qrPoll: vi.fn(),
  importCookies: vi.fn(),
  setPhone: vi.fn(),
  removeAccount: vi.fn(),
  settings: vi.fn(),
  saveSettings: vi.fn(),
  notifyTest: vi.fn(),
  proxyTest: vi.fn(),
  proxyFetch: vi.fn(),
  project: vi.fn(),
  createTask: vi.fn(),
  startTasks: vi.fn(),
  tasks: vi.fn(),
  updateTask: vi.fn(),
  startTask: vi.fn(),
  deleteTask: vi.fn(),
  taskConfig: vi.fn(),
  stopTask: vi.fn(),
  logs: vi.fn(),
  logStreamUrl: vi.fn((id?: number, after?: number) => {
    const params = new URLSearchParams();
    if (id != null) params.set("task", String(id));
    if (after != null) params.set("after", String(after));
    const qs = params.toString();
    return `/api/logs/stream${qs ? `?${qs}` : ""}`;
  }),
  time: vi.fn(),
  syncTime: vi.fn(),
  update: vi.fn(),
  applyUpdate: vi.fn(),
  health: vi.fn(),
}));
const logMocks = vi.hoisted(() => ({ subscribeLogs: vi.fn(() => () => {}) }));
vi.mock("../lib/api.ts", async (orig) => ({ ...(await orig<object>()), api: mocks }));
vi.mock("../lib/logs.ts", async (orig) => ({
  ...(await orig<object>()),
  subscribeLogs: logMocks.subscribeLogs,
}));

import type { AuthState } from "../lib/api.ts";
import { resetHistoryStores, useHistory } from "../lib/history.ts";
import { resetProjectHistory, useProjectHistory } from "../lib/projectHistory.ts";
import { TASK_DRAFT_KEY } from "../lib/taskDraft.ts";
import LogTab from "./LogTab.vue";
import ProblemsTab from "./ProblemsTab.vue";
import ProxyTab from "./ProxyTab.vue";
import SettingsTab from "./SettingsTab.vue";
import TasksTab from "./TasksTab.vue";
import UpdateTab from "./UpdateTab.vue";

const accounts = [{ uid: "10001", name: "alpha", face: "", level: 6, is_vip: false }];
const authState = {
  logged_in: true,
  uid: "10001",
  name: "alpha",
  level: 6,
  accounts,
  phone: "",
};
const ctx = {
  project_id: 77,
  project_name: "BW 2026",
  project_url: "https://show.bilibili.com/platform/detail.html?id=77",
  username: "alpha",
  phone: "",
  is_hot_project: false,
  sales_dates: [],
  selected_date: null,
  ticket_options: [
    {
      id: 9,
      price: 10000,
      desc: "VIP",
      display: "Day1 - VIP - ￥100.0",
      screen: "Day1",
      screen_id: 5,
      project_id: 77,
      sale_status: "",
      sale_start: "2026-06-01 12:00:00",
    },
  ],
  buyers: [{ id: 1, name: "张三", id_type: 0 }],
  addresses: [{ id: 3, name: "张三", phone: "1", prov: "上海", city: "", area: "", addr: "x路" }],
};
const baseTask = {
  id: 1,
  name: "config.json",
  account_uid: "10001",
  account_name: "alpha",
  project_input: "77",
  date: null,
  project_id: 77,
  project_url: "https://show.bilibili.com/platform/detail.html?id=77",
  project_name: "BW 2026",
  ticket_display: "Day1 - VIP - ￥100.0",
  sale_start: "2026-06-01 12:00:00",
  ticket_index: 0,
  buyer_indices: [0],
  address_index: 0,
  buyer: "张三",
  tel: "13800000000",
  time_start: "",
  interval_ms: 300,
  retry_limit: 20,
  max_rounds: null,
  notify: true,
  prearm: true,
  use_clash_proxy: false,
  clash_proxy_url: null,
  created_at: 1,
  updated_at: 1,
  status: "success",
  result: { message: "任务结束：success", payment: { payment_code_url: "weixin://pay/777" } },
};

/** Builds an empty paginated log response fixture. */
function emptyLogPage() {
  return {
    events: [],
    total: 0,
    limit: 200,
    has_more: false,
    capacity: 5000,
    latest_seq: 0,
    task_ids: [],
  };
}

/** Seeds the on-mount API calls with default fixtures. */
function seedTasksMocks(tasks: object[] = []) {
  mocks.authState.mockResolvedValue(authState);
  mocks.tasks.mockResolvedValue(tasks);
  mocks.time.mockResolvedValue({ timeoffset: 0, source: "local" });
  mocks.settings.mockResolvedValue({
    https_proxy: "",
    proxyIncludeDirect: true,
    proxyAssignmentStrategy: "balanced",
    clashProxyMaxPorts: 3,
  });
  mocks.logs.mockResolvedValue(emptyLogPage());
}

const mountedWrappers: VueWrapper[] = [];
let toastApi: ReturnType<typeof useToast> | undefined;

/** Mounts a view and records the wrapper for teardown before clearing the DOM. */
function mountView(component: Component): VueWrapper {
  const Host = defineComponent({
    setup() {
      toastApi = useToast();
      return () => h(component);
    },
  });
  const wrapper = mount(Host) as VueWrapper;
  mountedWrappers.push(wrapper);
  return wrapper;
}

/** Returns concatenated title and description text from active toasts. */
function toastText(): string {
  return (toastApi?.toasts.value ?? [])
    .flatMap((toast) => [toast.title, toast.description])
    .filter((part): part is string => typeof part === "string" && part.length > 0)
    .join(" ");
}

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  resetHistoryStores();
  resetProjectHistory();
});
afterEach(() => {
  for (const wrapper of mountedWrappers.splice(0)) {
    wrapper.unmount();
  }
  toastApi?.clear();
  toastApi = undefined;
  document.body.innerHTML = "";
});

/** Clicks a teleported dropdown menu item rendered under `document.body`. */
function clickMenuItem(testId: string) {
  const el = document.body.querySelector<HTMLElement>(`[data-testid="${testId}"]`);
  if (!el) throw new Error(`missing menu item: ${testId}`);
  el.click();
}

/** Returns the text of the currently open teleported dropdown menu. */
function openMenuText(): string {
  return document.body.querySelector('[role="menu"]')?.textContent ?? "";
}

describe("LogTab", () => {
  it("loads only the newest page and sizes the virtual spacer from the total", async () => {
    const latest = Array.from({ length: 200 }, (_, i) => ({
      seq: 4801 + i,
      task_id: 1,
      ts: 0,
      kind: "log",
      message: `m${4801 + i}`,
    }));
    mocks.logs.mockResolvedValue({
      ...emptyLogPage(),
      events: latest,
      total: 5000,
      has_more: true,
      latest_seq: 5000,
      task_ids: [1, 2],
    });
    const w = mountView(LogTab);
    await flushPromises();
    expect(mocks.logs).toHaveBeenCalledWith({ task: undefined, text: undefined, limit: 200 });
    expect(logMocks.subscribeLogs).toHaveBeenCalledWith(
      "/api/logs/stream?after=5000",
      expect.any(Function),
      expect.any(Function),
    );
    expect(w.get('[data-testid="log-spacer"]').attributes("style")).toContain(
      `height: ${5000 * 22}px`,
    );
    const lines = w.findAll('[data-testid="log-line"]');
    expect(lines.length).toBeGreaterThan(0);
    expect(lines.length).toBeLessThan(200);
    expect(lines.at(-1)?.text()).toContain("m5000");
    expect(w.get('[data-testid="log"]').text()).not.toContain("m4801");
  });

  it("loads the previous page when scrolling to the top", async () => {
    const latest = [
      { seq: 3, task_id: 1, ts: 0, kind: "log", message: "m3" },
      { seq: 4, task_id: 1, ts: 0, kind: "log", message: "m4" },
    ];
    mocks.logs
      .mockResolvedValueOnce({
        ...emptyLogPage(),
        events: latest,
        total: 4,
        has_more: true,
        latest_seq: 4,
        task_ids: [1],
      })
      .mockResolvedValueOnce({
        ...emptyLogPage(),
        events: [
          { seq: 1, task_id: 1, ts: 0, kind: "log", message: "m1" },
          { seq: 2, task_id: 1, ts: 0, kind: "log", message: "m2" },
        ],
        total: 4,
        latest_seq: 4,
        task_ids: [1],
      });
    const w = mountView(LogTab);
    await flushPromises();
    const box = w.get('[data-testid="log"]');
    box.element.scrollTop = 0;
    await box.trigger("scroll");
    await flushPromises();
    expect(mocks.logs).toHaveBeenLastCalledWith({
      task: undefined,
      text: undefined,
      before: 3,
      limit: 200,
    });
    const lines = w.findAll('[data-testid="log-line"]');
    expect(lines.map((line) => line.text().trim().slice(-2))).toEqual(["m1", "m2", "m3", "m4"]);
  });
});

describe("ProblemsTab", () => {
  it("lists tips and resource links", () => {
    const w = mountView(ProblemsTab);
    expect(w.findAll("li")).toHaveLength(4);
    expect(w.findAll("a").map((a) => a.attributes("href"))).toContain(
      "https://github.com/CDDKL/biliTickerBuy-rs/issues",
    );
  });
});

describe("SettingsTab", () => {
  it("loads, edits and saves settings", async () => {
    mocks.settings.mockResolvedValue({ barkToken: "", notifyRetries: 3 });
    mocks.saveSettings.mockImplementation(async (s: object) => s);
    const w = mountView(SettingsTab);
    await flushPromises();
    await w.get('[data-testid="setting-barkToken"]').setValue("BT");
    await w.get('[data-testid="save-settings"]').trigger("click");
    await flushPromises();
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ barkToken: "BT", notifyRetries: 3 }),
    );
    expect(w.get('[data-testid="save-settings"]').text()).toContain("已保存");
    expect(toastText()).toContain("已保存");
  });
  it("shows server errors as floating toasts", async () => {
    mocks.settings.mockRejectedValue(new Error("boom"));
    const w = mountView(SettingsTab);
    await flushPromises();
    expect(toastText()).toContain("boom");
    expect(w.find('[role="alert"]').exists()).toBe(false);
  });
});

describe("ProxyTab", () => {
  it("saves proxy list, tests connectivity and fetches from API", async () => {
    mocks.settings.mockResolvedValue({
      https_proxy: "http://a:1,http://b:2",
      proxyApiUrl: "",
      proxyApiProtocol: "auto",
      proxyIncludeDirect: true,
    });
    mocks.saveSettings.mockImplementation(async (s: object) => s);
    mocks.proxyTest.mockResolvedValue({
      results: [],
      output: "代理连通性测试结果:\n✅ [1] 直连",
    });
    mocks.proxyFetch.mockResolvedValue({
      proxies: ["http://8.8.8.8:1"],
      count: 1,
      proxy_string: "http://8.8.8.8:1",
      text: "http://8.8.8.8:1",
      masked_api_url: "http://example/api?key=***",
      message: "✅ 已获取 1 个代理",
    });
    const w = mountView(ProxyTab);
    await flushPromises();
    expect(mocks.settings).toHaveBeenCalled();
    expect(
      (w.get('[data-testid="setting-https_proxy"]').element as HTMLTextAreaElement).value,
    ).toBe("http://a:1\nhttp://b:2");
    expect(w.get('[data-testid="proxy-settings-warnings"]').text()).toContain("本地直连出口");
    expect(w.get('[data-testid="proxy-settings-warnings"]').text()).toContain("均匀分配");
    await w.get('[data-testid="setting-https_proxy"]').setValue("http://c:3\nhttp://d:4");
    await w.get('[data-testid="save-proxy"]').trigger("click");
    await flushPromises();
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ https_proxy: "http://c:3,http://d:4" }),
    );
    expect(w.get('[data-testid="save-proxy"]').text()).toContain("已保存");
    expect(toastText()).toContain("代理配置已保存");

    await w.get('[data-testid="test-proxy"]').trigger("click");
    await flushPromises();
    expect(mocks.proxyTest).toHaveBeenCalledWith("http://c:3,http://d:4", 10);
    expect(w.get('[data-testid="proxy-test-result"]').text()).toContain("代理连通性测试结果");
    expect(w.get('[data-testid="test-proxy"]').text()).toContain("测试完成");

    await w.get('[data-testid="setting-proxyApiUrl"]').setValue("http://example/api");
    await w.get('[data-testid="fetch-proxy"]').trigger("click");
    await flushPromises();
    expect(mocks.proxyFetch).toHaveBeenCalledWith("http://example/api", "auto");
    expect(toastText()).toContain("已获取 1 个代理");
    expect(w.get('[data-testid="fetch-proxy"]').text()).toContain("已获取");
    expect(
      (w.get('[data-testid="setting-https_proxy"]').element as HTMLTextAreaElement).value,
    ).toBe("http://8.8.8.8:1");
  });

  it("saves the Clash proxy port cap and warns about balanced overlap", async () => {
    mocks.settings.mockResolvedValue({
      https_proxy: "http://1.1.1.1:1,http://2.2.2.2:2",
      proxyApiUrl: "",
      proxyApiProtocol: "auto",
      proxyIncludeDirect: false,
      proxyAssignmentStrategy: "balanced",
      clashProxyMaxPorts: 3,
    });
    mocks.saveSettings.mockImplementation(async (s: object) => s);
    const w = mountView(ProxyTab);
    await flushPromises();
    expect(
      (w.get('[data-testid="setting-clashProxyMaxPorts"]').element as HTMLInputElement).value,
    ).toBe("3");
    expect(w.get('[data-testid="proxy-settings-warnings"]').text()).toContain("共用同一个代理出口");
    expect(w.get('[data-testid="proxy-settings-warnings"]').text()).not.toContain("本地直连");
    await w.get('[data-testid="setting-clashProxyMaxPorts"]').setValue("5");
    await w.get('[data-testid="save-proxy-strategy"]').trigger("click");
    await flushPromises();
    expect(mocks.saveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ clashProxyMaxPorts: 5 }),
    );
  });
});

describe("TasksTab", () => {
  it("shows task cards, opens logs on card click and deletes from the menu", async () => {
    seedTasksMocks([baseTask]);
    mocks.logs.mockResolvedValue({
      ...emptyLogPage(),
      events: [{ seq: 1, task_id: 1, ts: 1, kind: "log", message: "[100009] 库存不足" }],
      total: 1,
      latest_seq: 1,
      task_ids: [1],
    });
    const clickSpy = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    mocks.taskConfig.mockResolvedValue({ buyer: "张三", cookies: [] });
    const w = mountView(TasksTab);
    await flushPromises();
    const card = w.get('[data-testid="task-card"]');
    expect(card.get('[data-testid="task-activity-name"]').text()).toBe("BW 2026");
    expect(card.get('[data-testid="task-ticket"]').text()).toBe("Day1 - VIP - ￥100.0");
    expect(card.get('[data-testid="task-buyer"]').text()).toBe("张三");
    expect(card.get('[data-testid="task-account"]').text()).toBe("alpha");
    expect(card.get('[data-testid="task-interval"]').text()).toBe("300ms");
    expect(card.text()).toContain("抢票成功");
    expect(card.find('[data-testid="edit-task"]').exists()).toBe(true);
    expect(card.find('[data-testid="start-task"]').exists()).toBe(true);
    expect(card.find('[data-testid="stop-task"]').exists()).toBe(false);
    const tasksGrid = w.get('[data-testid="tasks"]');
    expect(tasksGrid.element.lastElementChild?.getAttribute("data-testid")).toBe("add-task");

    await w.get('[data-testid="task-menu"]').trigger("click");
    expect(openMenuText()).toContain("导出配置");
    expect(openMenuText()).toContain("删除任务");
    expect(openMenuText()).not.toContain("编辑");
    expect(openMenuText()).not.toContain("开始任务");
    expect(openMenuText()).not.toContain("停止任务");
    clickMenuItem("export-task");
    await flushPromises();
    expect(mocks.taskConfig).toHaveBeenCalledWith(1);
    expect(clickSpy).toHaveBeenCalled();

    await w.get('[data-testid="task-card"]').trigger("click");
    await flushPromises();
    expect(w.get('[data-testid="task-log-dialog"]').text()).toContain("[100009] 库存不足");
    expect(logMocks.subscribeLogs).toHaveBeenCalledWith(
      "/api/logs/stream?task=1&after=1",
      expect.any(Function),
      expect.any(Function),
    );
    await w.get('[data-testid="task-log-close"]').trigger("click");
    expect(w.find('[data-testid="task-log-dialog"]').exists()).toBe(false);

    mocks.tasks.mockResolvedValue([]);
    mocks.deleteTask.mockResolvedValue({ removed: 1 });
    await w.get('[data-testid="task-menu"]').trigger("click");
    clickMenuItem("delete-task");
    await flushPromises();
    expect(mocks.deleteTask).toHaveBeenCalledWith(1);
    expect(w.find('[data-testid="task-card"]').exists()).toBe(false);
    expect(w.find('[data-testid="empty-tasks"]').exists()).toBe(true);
    const empty = w.get('[data-testid="empty-tasks"]');
    expect(empty.element.firstElementChild?.getAttribute("data-testid")).toBe("add-task");
    expect(empty.element.lastElementChild?.textContent).toContain("还没有任务，请添加");
    clickSpy.mockRestore();
  });

  it("adds a task through the modal with account selection and start time validation", async () => {
    seedTasksMocks([]);
    mocks.project.mockResolvedValue(ctx);
    mocks.createTask.mockResolvedValue({ task_ids: [2], task: { ...baseTask, id: 2 } });
    const w = mountView(TasksTab);
    await flushPromises();
    await w.get('[data-testid="add-task"]').trigger("click");
    expect(w.find('[data-testid="task-dialog"]').exists()).toBe(true);
    expect(w.get('[data-testid="task-account-select"]').text()).toContain("UID 10001");

    mocks.tasks.mockResolvedValue([]);
    await w.get('[data-testid="project-input"]').setValue("77");
    await w.get('[data-testid="project-query"]').trigger("click");
    await flushPromises();
    expect(mocks.project).toHaveBeenCalledWith("77", undefined, "10001");
    expect(w.get('[data-testid="ticket-select"]').text()).toContain("Day1 - VIP");
    expect(w.get('fieldset[data-slot="fieldset"]').classes().join(" ")).toContain(
      "grid-cols-[repeat(auto-fill,minmax(6.5rem,1fr))]",
    );
    await w.get('[role="checkbox"]').trigger("click");
    const submit = w.get('[data-testid="task-submit"]');
    expect(submit.attributes("disabled")).toBeDefined();

    await w.get('[data-testid="buyer-name"]').setValue("张三");
    await w.get('[data-testid="buyer-tel"]').setValue("13800000000");
    await w.get('[data-testid="time-start"]').setValue("tomorrow");
    expect(w.get('[data-testid="task-dialog"]').text()).toContain("时间格式应为");
    expect(submit.attributes("disabled")).toBeDefined();
    await w.get('[data-testid="time-start"]').setValue("2026-10-01 12:00:00");
    await w.get('[data-testid="interval-ms"]').setValue(250);
    expect(w.get('[data-testid="use-clash-proxy"]').attributes("aria-checked")).toBe("false");
    await w.get('[data-testid="use-clash-proxy"]').trigger("click");
    expect(w.get('[data-testid="use-clash-proxy"]').attributes("aria-checked")).toBe("true");
    expect(submit.attributes("disabled")).toBeUndefined();

    mocks.tasks.mockResolvedValue([{ ...baseTask, id: 2, status: "running" }]);
    await submit.trigger("click");
    await flushPromises();
    expect(mocks.createTask).toHaveBeenCalledWith(
      expect.objectContaining({
        account_uid: "10001",
        project_input: "77",
        project_id: 77,
        ticket_index: 0,
        buyer_indices: [0],
        address_index: 0,
        buyer: "张三",
        tel: "13800000000",
        time_start: "2026-10-01 12:00:00",
        interval_ms: 250,
        use_clash_proxy: true,
      }),
    );
    expect(w.find('[data-testid="task-dialog"]').exists()).toBe(false);
    expect(w.get('[data-testid="task-card"]').text()).toContain("运行中");
  });

  it("edits a stopped task with prefilled fields", async () => {
    const idleTask = { ...baseTask, status: "idle", result: null, use_clash_proxy: true };
    seedTasksMocks([idleTask]);
    mocks.project.mockResolvedValue(ctx);
    mocks.updateTask.mockResolvedValue({ ...idleTask, buyer: "李四" });
    const w = mountView(TasksTab);
    await flushPromises();
    await w.get('[data-testid="edit-task"]').trigger("click");
    await flushPromises();
    expect(mocks.project).toHaveBeenCalledWith("77", undefined, "10001");
    expect((w.get('[data-testid="buyer-name"]').element as HTMLInputElement).value).toBe("张三");
    expect((w.get('[data-testid="task-dialog"]').element as HTMLElement).textContent).toContain(
      "编辑任务",
    );
    expect(w.get('[data-testid="use-clash-proxy"]').attributes("aria-checked")).toBe("true");
    await w.get('[data-testid="buyer-name"]').setValue("李四");
    mocks.tasks.mockResolvedValue([{ ...idleTask, buyer: "李四", use_clash_proxy: false }]);
    await w.get('[data-testid="use-clash-proxy"]').trigger("click");
    expect(w.get('[data-testid="use-clash-proxy"]').attributes("aria-checked")).toBe("false");
    await w.get('[data-testid="task-submit"]').trigger("click");
    await flushPromises();
    expect(mocks.updateTask).toHaveBeenCalledWith(
      1,
      expect.objectContaining({
        buyer: "李四",
        buyer_indices: [0],
        interval_ms: 300,
        use_clash_proxy: false,
      }),
    );
    expect(toastText()).toContain("任务已更新");
  });

  it("edits a running task and can save and run immediately", async () => {
    const runningTask = { ...baseTask, status: "running", result: null };
    seedTasksMocks([runningTask]);
    mocks.project.mockResolvedValue(ctx);
    mocks.updateTask.mockResolvedValue({ ...runningTask, status: "idle", buyer: "李四" });
    mocks.startTask.mockResolvedValue({ ...runningTask, buyer: "李四" });
    const w = mountView(TasksTab);
    await flushPromises();
    const card = w.get('[data-testid="task-card"]');
    expect(card.find('[data-testid="stop-task"]').exists()).toBe(true);
    expect(card.find('[data-testid="start-task"]').exists()).toBe(false);
    await card.get('[data-testid="edit-task"]').trigger("click");
    await flushPromises();
    expect(w.get('[data-testid="edit-running-alert"]').text()).toContain("保存并运行");
    await w.get('[data-testid="buyer-name"]').setValue("李四");
    mocks.tasks.mockResolvedValue([{ ...runningTask, buyer: "李四" }]);
    await w.get('[data-testid="task-submit-run"]').trigger("click");
    await flushPromises();
    expect(mocks.updateTask).toHaveBeenCalledWith(1, expect.objectContaining({ buyer: "李四" }));
    expect(mocks.startTask).toHaveBeenCalledWith(1);
    expect(w.find('[data-testid="task-dialog"]').exists()).toBe(false);
    expect(toastText()).toContain("任务已更新并开始运行");
    expect(w.get('[data-testid="task-card"]').text()).toContain("运行中");
  });

  it("runs start and stop actions from the task card without opening logs", async () => {
    const runningTask = { ...baseTask, status: "running", result: null };
    seedTasksMocks([runningTask]);
    mocks.stopTask.mockResolvedValue({ id: 1 });
    mocks.startTask.mockResolvedValue({ ...runningTask, status: "running" });
    const w = mountView(TasksTab);
    await flushPromises();
    mocks.tasks.mockResolvedValue([{ ...runningTask, status: "stopped", result: null }]);
    await w.get('[data-testid="stop-task"]').trigger("click");
    await flushPromises();
    expect(mocks.stopTask).toHaveBeenCalledWith(1);
    expect(w.find('[data-testid="task-log-dialog"]').exists()).toBe(false);
    expect(toastText()).toContain("已发送停止请求");
    expect(w.find('[data-testid="start-task"]').exists()).toBe(true);

    mocks.tasks.mockResolvedValue([runningTask]);
    await w.get('[data-testid="start-task"]').trigger("click");
    await flushPromises();
    expect(mocks.startTask).toHaveBeenCalledWith(1);
    expect(w.find('[data-testid="task-log-dialog"]').exists()).toBe(false);
    expect(w.find('[data-testid="stop-task"]').exists()).toBe(true);
    expect(toastText()).toContain("任务 #1 已开始");
  });

  it("shows proxy-exit and shared-account warnings on tasks and in the add modal", async () => {
    seedTasksMocks([
      { ...baseTask, id: 1, status: "idle", result: null, time_start: "" },
      { ...baseTask, id: 2, status: "queued", result: null, time_start: "" },
    ]);
    const w = mountView(TasksTab);
    await flushPromises();
    expect(w.get('[data-testid="task-proxy-exit-warning"]').text()).toContain("本地直连出口");
    expect(w.get('[data-testid="task-same-account-warning"]').text()).toContain("同一账号");
    await w.get('[data-testid="add-task"]').trigger("click");
    const dialog = w.get('[data-testid="task-dialog"]');
    expect(dialog.find('[data-testid="modal-same-account-warning"]').exists()).toBe(true);
    expect(dialog.find('[data-testid="modal-proxy-exit-warning"]').text()).toContain(
      "本地直连出口",
    );
    await w.get('[data-testid="use-clash-proxy"]').trigger("click");
    expect(w.get('[data-testid="clash-port-hint"]').text()).toContain("最多使用 3 个节点端口");
  });

  it("prefills task modal fields from history and remembers them after submit", async () => {
    seedTasksMocks([]);
    const twoAddressesCtx = {
      ...ctx,
      addresses: [
        ...ctx.addresses,
        { id: 4, name: "李四", phone: "2", prov: "北京", city: "", area: "", addr: "y路" },
      ],
    };
    mocks.project.mockResolvedValue(twoAddressesCtx);
    mocks.createTask.mockResolvedValue({ task_ids: [3], task: { ...baseTask, id: 3 } });
    const projectHistory = useProjectHistory();
    const buyerHistory = useHistory("task-buyer");
    const telHistory = useHistory("task-tel");
    const addressHistory = useHistory("task-address");
    projectHistory.add({ project_id: 77, project_name: "BW 2026" });
    buyerHistory.add("历史联系人");
    telHistory.add("13911112222");
    addressHistory.add("李四 2 北京y路");

    const w = mountView(TasksTab);
    await flushPromises();
    await w.get('[data-testid="add-task"]').trigger("click");
    const projectInput = w.get('[data-testid="project-input"]');
    expect((projectInput.element as HTMLInputElement).value).toBe("");
    await projectInput.trigger("focus");
    await flushPromises();
    const dropdown = document.body.querySelector('[data-testid="history-dropdown"]');
    expect(dropdown?.textContent).toContain("BW 2026（ID 77）");
    expect(dropdown?.textContent).not.toContain("https://");
    document.body.querySelector<HTMLElement>('[data-testid="history-option"]')?.click();
    await flushPromises();
    expect((projectInput.element as HTMLInputElement).value).toBe("77");
    await w.get('[data-testid="project-query"]').trigger("click");
    await flushPromises();
    expect(w.get('[data-testid="address-select"]').text()).toContain("李四 2 北京y路");
    const buyerGroup = w.get('[data-testid="task-dialog"]').text();
    expect(buyerGroup).toContain("张三");
    expect(buyerGroup).not.toContain("身份证");
    expect((w.get('[data-testid="buyer-name"]').element as HTMLInputElement).value).toBe(
      "历史联系人",
    );
    expect((w.get('[data-testid="buyer-tel"]').element as HTMLInputElement).value).toBe(
      "13911112222",
    );

    await w.get('[role="checkbox"]').trigger("click");
    await w.get('[data-testid="buyer-name"]').setValue("新联系人");
    await w.get('[data-testid="buyer-tel"]').setValue("13700000000");
    await w.get('[data-testid="task-submit"]').trigger("click");
    await flushPromises();
    expect(mocks.createTask).toHaveBeenCalledWith(
      expect.objectContaining({
        buyer: "新联系人",
        tel: "13700000000",
        address_index: 1,
      }),
    );
    expect(buyerHistory.latest.value).toBe("新联系人");
    expect(telHistory.latest.value).toBe("13700000000");
    expect(addressHistory.latest.value).toBe("李四 2 北京y路");
  });

  it("records queried activities in the project dropdown and supports removal", async () => {
    seedTasksMocks([]);
    mocks.project.mockResolvedValue(ctx);
    const projects = useProjectHistory();
    const w = mountView(TasksTab);
    await flushPromises();
    await w.get('[data-testid="add-task"]').trigger("click");
    await w.get('[data-testid="project-input"]').setValue("77");
    await w.get('[data-testid="project-query"]').trigger("click");
    await flushPromises();
    expect(projects.items.value).toEqual([{ project_id: 77, project_name: "BW 2026" }]);
    await w.get('[data-testid="task-cancel"]').trigger("click");
    await flushPromises();

    await w.get('[data-testid="add-task"]').trigger("click");
    const input = w.get('[data-testid="project-input"]');
    await input.trigger("focus");
    await flushPromises();
    const dropdown = () =>
      document.body.querySelector<HTMLElement>('[data-testid="history-dropdown"]');
    expect(dropdown()?.textContent).toContain("BW 2026（ID 77）");
    expect(document.body.querySelector('[data-testid="history-create"]')).toBeNull();

    document.body
      .querySelector<HTMLElement>('[aria-label="删除历史记录 BW 2026（ID 77）"]')
      ?.click();
    await flushPromises();
    expect(projects.items.value).toEqual([]);
    expect(dropdown()).toBeNull();

    await input.setValue("88");
    await flushPromises();
    expect(dropdown()).toBeNull();
    await w.get('[data-testid="task-cancel"]').trigger("click");
    await flushPromises();
  });

  it("auto-queries recognized activity links and numeric ids without clicking query", async () => {
    vi.useFakeTimers();
    try {
      seedTasksMocks([]);
      mocks.project.mockResolvedValue(ctx);
      const w = mountView(TasksTab);
      await flushPromises();
      await w.get('[data-testid="add-task"]').trigger("click");
      const link = "https://show.bilibili.com/platform/detail.html?id=77";
      await w.get('[data-testid="project-input"]').setValue(link);
      await flushPromises();
      expect(mocks.project).not.toHaveBeenCalled();
      await vi.advanceTimersByTimeAsync(500);
      await flushPromises();
      expect(mocks.project).toHaveBeenCalledWith(link, undefined, "10001");
      expect(w.get('[data-testid="task-dialog"]').text()).toContain("BW 2026");
      expect(w.get('[data-testid="ticket-select"]').text()).toContain("Day1 - VIP");

      await w.get('[data-testid="project-input"]').setValue("not-a-link");
      await flushPromises();
      expect(w.get('[data-testid="task-dialog"]').text()).not.toContain("BW 2026");

      await w.get('[data-testid="project-input"]').setValue("77");
      await flushPromises();
      await vi.advanceTimersByTimeAsync(500);
      await flushPromises();
      expect(mocks.project).toHaveBeenLastCalledWith("77", undefined, "10001");
      expect(w.get('[data-testid="task-dialog"]').text()).toContain("BW 2026");
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps modal content when switching the ticket account", async () => {
    vi.useFakeTimers();
    try {
      seedTasksMocks([]);
      const beta = { ...accounts[0], uid: "10002", name: "beta" };
      mocks.authState.mockResolvedValue({ ...authState, accounts: [accounts[0], beta] });
      mocks.project.mockImplementation(async (_input: string, _date?: string, uid?: string) =>
        uid === "10002" ? { ...ctx, username: "beta" } : ctx,
      );
      const w = mountView(TasksTab);
      await flushPromises();
      await w.get('[data-testid="add-task"]').trigger("click");
      await w.get('[data-testid="project-input"]').setValue("77");
      await vi.advanceTimersByTimeAsync(500);
      await flushPromises();
      expect(w.get('[data-testid="task-dialog"]').text()).toContain("BW 2026");
      await w.get('[role="checkbox"]').trigger("click");
      await w.get('[data-testid="buyer-name"]').setValue("张三");
      await w.get('[data-testid="buyer-tel"]').setValue("13800000000");
      await w.get('[data-testid="time-start"]').setValue("2026-10-01 12:00:00");
      await w.get('[data-testid="interval-ms"]').setValue(250);
      await w.get('[data-testid="retry-limit"]').setValue(9);
      await w.get('[data-testid="max-rounds"]').setValue(3);

      await w.get('[data-testid="task-account-select"]').trigger("click");
      await flushPromises();
      const option = [...document.body.querySelectorAll<HTMLElement>('[role="option"]')].find(
        (el) => el.textContent?.includes("beta"),
      );
      expect(option).toBeDefined();
      option!.dispatchEvent(new Event("pointerup", { bubbles: true }));
      await flushPromises();
      await vi.advanceTimersByTimeAsync(500);
      await flushPromises();
      expect(mocks.project).toHaveBeenLastCalledWith("77", undefined, "10002");

      const dialog = w.get('[data-testid="task-dialog"]');
      expect(dialog.text()).toContain("BW 2026");
      expect(w.get('[data-testid="ticket-select"]').text()).toContain("Day1 - VIP");
      expect(w.get('[role="checkbox"]').attributes("aria-checked")).toBe("true");
      expect((w.get('[data-testid="project-input"]').element as HTMLInputElement).value).toBe("77");
      expect((w.get('[data-testid="buyer-name"]').element as HTMLInputElement).value).toBe("张三");
      expect((w.get('[data-testid="buyer-tel"]').element as HTMLInputElement).value).toBe(
        "13800000000",
      );
      expect((w.get('[data-testid="time-start"]').element as HTMLInputElement).value).toBe(
        "2026-10-01 12:00:00",
      );
      expect((w.get('[data-testid="interval-ms"]').element as HTMLInputElement).value).toBe("250");
      expect((w.get('[data-testid="retry-limit"]').element as HTMLInputElement).value).toBe("9");
      expect((w.get('[data-testid="max-rounds"]').element as HTMLInputElement).value).toBe("3");
      expect(w.get('[data-testid="task-submit"]').attributes("disabled")).toBeUndefined();
    } finally {
      vi.useRealTimers();
    }
  });

  it("caches the add-task form draft across closes and resets on clear", async () => {
    seedTasksMocks([]);
    mocks.project.mockResolvedValue(ctx);
    const w = mountView(TasksTab);
    await flushPromises();
    await w.get('[data-testid="add-task"]').trigger("click");
    expect(w.find('[data-testid="task-clear"]').exists()).toBe(true);
    await w.get('[data-testid="project-input"]').setValue("77");
    await w.get('[data-testid="project-query"]').trigger("click");
    await flushPromises();
    await w.get('[role="checkbox"]').trigger("click");
    await w.get('[data-testid="buyer-name"]').setValue("张三");
    await w.get('[data-testid="buyer-tel"]').setValue("13800000000");
    await w.get('[data-testid="time-start"]').setValue("2026-10-01 12:00:00");
    await w.get('[data-testid="interval-ms"]').setValue(250);
    await w.get('[data-testid="retry-limit"]').setValue(9);
    await w.get('[data-testid="max-rounds"]').setValue(3);
    await w.get('[data-testid="use-clash-proxy"]').trigger("click");
    await w.get('[data-testid="task-cancel"]').trigger("click");
    await flushPromises();
    expect(localStorage.getItem(TASK_DRAFT_KEY)).not.toBeNull();

    await w.get('[data-testid="add-task"]').trigger("click");
    expect(mocks.project).toHaveBeenCalledTimes(1);
    expect((w.get('[data-testid="project-input"]').element as HTMLInputElement).value).toBe("77");
    expect(w.get('[data-testid="task-dialog"]').text()).toContain("BW 2026");
    expect((w.get('[data-testid="buyer-name"]').element as HTMLInputElement).value).toBe("张三");
    expect((w.get('[data-testid="buyer-tel"]').element as HTMLInputElement).value).toBe(
      "13800000000",
    );
    expect((w.get('[data-testid="time-start"]').element as HTMLInputElement).value).toBe(
      "2026-10-01 12:00:00",
    );
    expect((w.get('[data-testid="interval-ms"]').element as HTMLInputElement).value).toBe("250");
    expect((w.get('[data-testid="retry-limit"]').element as HTMLInputElement).value).toBe("9");
    expect((w.get('[data-testid="max-rounds"]').element as HTMLInputElement).value).toBe("3");
    expect(w.get('[data-testid="use-clash-proxy"]').attributes("aria-checked")).toBe("true");

    await w.get('[data-testid="task-clear"]').trigger("click");
    await flushPromises();
    expect(localStorage.getItem(TASK_DRAFT_KEY)).toBeNull();
    expect(w.get('[data-testid="task-dialog"]').text()).not.toContain("BW 2026");
    expect((w.get('[data-testid="project-input"]').element as HTMLInputElement).value).toBe("");
    expect((w.get('[data-testid="time-start"]').element as HTMLInputElement).value).toBe("");
    expect((w.get('[data-testid="interval-ms"]').element as HTMLInputElement).value).toBe("1000");
    expect((w.get('[data-testid="retry-limit"]').element as HTMLInputElement).value).toBe("20");
    expect((w.get('[data-testid="max-rounds"]').element as HTMLInputElement).value).toBe("");
    expect(w.get('[data-testid="use-clash-proxy"]').attributes("aria-checked")).toBe("false");

    await w.get('[data-testid="task-cancel"]').trigger("click");
    await flushPromises();
    await w.get('[data-testid="add-task"]').trigger("click");
    expect(w.get('[data-testid="task-dialog"]').text()).not.toContain("BW 2026");
    expect((w.get('[data-testid="time-start"]').element as HTMLInputElement).value).toBe("");
    await w.get('[data-testid="task-cancel"]').trigger("click");
    await flushPromises();
  });

  it("clears the cached add-task draft after confirming a new task", async () => {
    seedTasksMocks([]);
    mocks.project.mockResolvedValue(ctx);
    mocks.createTask.mockResolvedValue({ task_ids: [2], task: { ...baseTask, id: 2 } });
    const w = mountView(TasksTab);
    await flushPromises();
    await w.get('[data-testid="add-task"]').trigger("click");
    await w.get('[data-testid="project-input"]').setValue("77");
    await w.get('[data-testid="project-query"]').trigger("click");
    await flushPromises();
    await w.get('[role="checkbox"]').trigger("click");
    await w.get('[data-testid="buyer-name"]').setValue("张三");
    await w.get('[data-testid="buyer-tel"]').setValue("13800000000");
    await w.get('[data-testid="time-start"]').setValue("2026-10-01 12:00:00");
    await w.get('[data-testid="task-submit"]').trigger("click");
    await flushPromises();
    expect(localStorage.getItem(TASK_DRAFT_KEY)).toBeNull();

    await w.get('[data-testid="add-task"]').trigger("click");
    expect(w.get('[data-testid="task-dialog"]').text()).not.toContain("BW 2026");
    expect((w.get('[data-testid="time-start"]').element as HTMLInputElement).value).toBe("");
    expect((w.get('[data-testid="interval-ms"]').element as HTMLInputElement).value).toBe("1000");
    await w.get('[data-testid="task-cancel"]').trigger("click");
    await flushPromises();
  });

  it("shows account count and manages accounts in a dialog", async () => {
    seedTasksMocks([]);
    mocks.authState
      .mockResolvedValueOnce({
        ...authState,
        accounts: [accounts[0], { ...accounts[0], uid: "10002", name: "beta" }],
      })
      .mockResolvedValueOnce(authState);
    mocks.removeAccount.mockResolvedValue({ removed: 1 });
    const w = mountView(TasksTab);
    await flushPromises();
    const header = w.find('[data-slot="header"]');
    expect(header.exists()).toBe(false);
    expect(w.get('[data-testid="empty-tasks"]').find('[data-testid="add-task"]').exists()).toBe(
      true,
    );
    const order = [
      ...w.element.querySelectorAll(
        '[data-testid="info-row"], [data-testid="tasks-toolbar"], [data-testid="empty-tasks"]',
      ),
    ].map((el) => el.getAttribute("data-testid"));
    expect(order).toEqual(["info-row", "tasks-toolbar", "empty-tasks"]);
    const infoRow = w.get('[data-testid="info-row"]');
    expect(infoRow.element.children).toHaveLength(2);
    expect(infoRow.find('[data-testid="account-count"]').exists()).toBe(true);
    expect(infoRow.find('[data-testid="contact-phone"]').exists()).toBe(true);
    const toolbar = w.get('[data-testid="tasks-toolbar"]');
    expect(toolbar.text()).toContain("时间源");
    expect(toolbar.find('[data-testid="refresh-tasks"]').exists()).toBe(true);
    expect(w.get('[data-testid="refresh-tasks"]').text()).toContain("刷新列表");
    expect(w.get('[data-testid="add-account"]').text()).toContain("添加账号");
    expect(w.get('[data-testid="add-account"]').classes().join(" ")).not.toContain("bg-primary");
    expect(w.findAll("button").some((b) => b.text().trim() === "刷新")).toBe(false);
    expect(w.get('[data-testid="account-count"]').text()).toContain("已登录 2 个账号");
    expect(w.find('[data-testid="edit-accounts"]').exists()).toBe(false);
    expect(w.findAll("table")).toHaveLength(0);
    await w.get('[data-testid="account-count"]').trigger("click");
    const dialog = w.get('[data-testid="account-list-dialog"]');
    expect(dialog.text()).toContain("alpha");
    expect(dialog.text()).toContain("beta");
    expect(dialog.get('[data-testid="account-list-close"]').attributes("data-slot")).toBe("close");
    await w.get('[data-testid="remove-account-10002"]').trigger("click");
    await flushPromises();
    expect(mocks.removeAccount).toHaveBeenCalledWith("10002");
    expect(w.get('[data-testid="account-count"]').text()).toContain("已登录 1 个账号");
    await w.get('[data-testid="account-list-close"]').trigger("click");
    expect(w.find('[data-testid="account-list-dialog"]').exists()).toBe(false);
  });

  it("renders the date filter with sales dates and closes the task modal cleanly", async () => {
    seedTasksMocks([]);
    mocks.project.mockResolvedValue({
      ...ctx,
      sales_dates: ["", "2026-06-01", "2026-06-02"],
    });
    const w = mountView(TasksTab);
    await flushPromises();
    await w.get('[data-testid="add-task"]').trigger("click");
    await w.get('[data-testid="project-input"]').setValue("77");
    await w.get('[data-testid="project-query"]').trigger("click");
    await flushPromises();
    const dateSelect = w.get('[data-testid="date-select"]');
    expect(dateSelect.text()).toContain("全部日期");
    await w.get('[data-testid="task-close"]').trigger("click");
    await flushPromises();
    expect(w.find('[data-testid="task-dialog"]').exists()).toBe(false);
  });

  it("fills cached contact phone and supports selecting, deleting, filtering and adding history", async () => {
    seedTasksMocks([]);
    const history = useHistory("contact-phone");
    history.add("13900000000");
    history.add("13800000000");
    const w = mountView(TasksTab);
    await flushPromises();
    const input = w.get('[data-testid="contact-phone"]');
    expect((input.element as HTMLInputElement).value).toBe("13800000000");

    const body = () => document.body;
    const dropdownEl = () => body().querySelector<HTMLElement>('[data-testid="history-dropdown"]');
    const optionEls = () => [
      ...body().querySelectorAll<HTMLElement>('[data-testid="history-option"]'),
    ];

    await input.trigger("focus");
    await flushPromises();
    const dropdown = dropdownEl();
    expect(dropdown).not.toBeNull();
    expect(dropdown?.parentElement).toBe(body());
    expect(dropdown?.style.position).toBe("fixed");
    expect(w.find('[data-testid="history-dropdown"]').exists()).toBe(false);
    expect(dropdown?.textContent).toContain("13800000000");
    expect(dropdown?.textContent).toContain("13900000000");

    const option = optionEls().find((b) => b.textContent?.includes("13900000000"));
    expect(option).toBeDefined();
    option!.click();
    await flushPromises();
    expect((input.element as HTMLInputElement).value).toBe("13900000000");
    expect(dropdownEl()).toBeNull();

    await input.trigger("focus");
    await flushPromises();
    body().querySelector<HTMLElement>('[aria-label="删除历史记录 13800000000"]')?.click();
    await flushPromises();
    expect(history.items.value).not.toContain("13800000000");
    expect(dropdownEl()?.textContent).not.toContain("13800000000");

    await input.setValue("13700000000");
    await flushPromises();
    expect(dropdownEl()?.textContent).toContain("13700000000");
    body().querySelector<HTMLElement>('[data-testid="history-create"]')?.click();
    await flushPromises();
    expect(history.items.value[0]).toBe("13700000000");
    expect(dropdownEl()).toBeNull();
  });

  it("turns the save-phone button into a success state, masks the saved number and shows a floating toast", async () => {
    seedTasksMocks([]);
    mocks.setPhone.mockResolvedValue({ phone: "13912345678" });
    const w = mountView(TasksTab);
    await flushPromises();
    const input = w.get('[data-testid="contact-phone"]');
    const button = () => w.get('[data-testid="save-phone"]');
    expect(button().text()).toContain("保存");
    expect(button().attributes("disabled")).toBeDefined();
    await input.setValue("13912345678");
    expect(button().attributes("disabled")).toBeUndefined();

    await button().trigger("click");
    await flushPromises();
    expect(mocks.setPhone).toHaveBeenCalledWith("13912345678");
    expect(button().text()).toContain("已保存");
    expect(button().attributes("disabled")).toBeDefined();
    expect((input.element as HTMLInputElement).value).toBe("139******78");
    expect(toastText()).toContain("手机号已保存");
    expect(w.find('[role="status"]').exists()).toBe(false);

    await input.trigger("focus");
    expect((input.element as HTMLInputElement).value).toBe("13912345678");
    await input.trigger("focusout");
    expect((input.element as HTMLInputElement).value).toBe("139******78");

    await input.setValue("13912345679");
    await flushPromises();
    expect((input.element as HTMLInputElement).value).toBe("13912345679");
    expect(button().text()).toContain("保存");
    expect(button().attributes("disabled")).toBeUndefined();
  });

  it("reverts the save-phone button from saved back to disabled after three seconds", async () => {
    vi.useFakeTimers();
    try {
      seedTasksMocks([]);
      mocks.setPhone.mockResolvedValue({ phone: "13912345678" });
      const w = mountView(TasksTab);
      await flushPromises();
      const input = w.get('[data-testid="contact-phone"]');
      await input.setValue("13912345678");
      const button = () => w.get('[data-testid="save-phone"]');
      expect(button().attributes("disabled")).toBeUndefined();
      await button().trigger("click");
      await flushPromises();
      expect(button().text()).toContain("已保存");
      await vi.advanceTimersByTimeAsync(2999);
      await flushPromises();
      expect(button().text()).toContain("已保存");
      await vi.advanceTimersByTimeAsync(1);
      await flushPromises();
      expect(button().text()).toContain("保存");
      expect(button().text()).not.toContain("已保存");
      expect(button().attributes("disabled")).toBeDefined();
    } finally {
      vi.useRealTimers();
    }
  });

  it("masks the phone loaded from the server while showing the full value on focus", async () => {
    mocks.authState.mockResolvedValue({ ...authState, phone: "13812345678" });
    mocks.tasks.mockResolvedValue([]);
    mocks.time.mockResolvedValue({ timeoffset: 0, source: "local" });
    mocks.logs.mockResolvedValue([]);
    const w = mountView(TasksTab);
    await flushPromises();
    const input = w.get('[data-testid="contact-phone"]');
    expect((input.element as HTMLInputElement).value).toBe("138******78");
    expect(w.get('[data-testid="save-phone"]').text()).toContain("保存");
    expect(w.get('[data-testid="save-phone"]').attributes("disabled")).toBeDefined();
    await input.trigger("focus");
    expect((input.element as HTMLInputElement).value).toBe("13812345678");
  });

  it("opens an add-account dialog, polls auth state while open and auto-closes after QR login", async () => {
    vi.useFakeTimers();
    try {
      seedTasksMocks([]);
      const loggedOut: AuthState = {
        ...authState,
        logged_in: false,
        uid: null,
        name: null,
        level: null,
        accounts: [],
      };
      const beta = { ...accounts[0], uid: "10002", name: "beta" };
      const loggedIn: AuthState = {
        ...loggedOut,
        logged_in: true,
        uid: "10002",
        name: "beta",
        accounts: [beta],
      };
      let current = loggedOut;
      mocks.authState.mockImplementation(async () => current);
      mocks.qrStart.mockReturnValue(new Promise(() => {}));
      const w = mountView(TasksTab);
      await flushPromises();
      await w.get('[data-testid="add-account"]').trigger("click");
      await flushPromises();
      expect(mocks.qrStart).toHaveBeenCalled();
      const dialog = w.get('[data-testid="add-account-dialog"]');
      expect(dialog.find('[data-testid="cookie-input"]').exists()).toBe(true);
      expect(dialog.get('[data-testid="add-account-count"]').text()).toBe("0");
      expect(dialog.find('[data-testid="add-account-empty"]').exists()).toBe(true);

      current = loggedIn;
      await vi.advanceTimersByTimeAsync(1000);
      await flushPromises();
      expect(w.get('[data-testid="add-account-count"]').text()).toBe("1");
      expect(w.get('[data-testid="account-count"]').text()).toContain("已登录 1 个账号");
      const items = w.findAll('[data-testid="add-account-item"]');
      expect(items).toHaveLength(1);
      expect(items[0].text()).toBe("beta(10002)");

      await w.get('[data-testid="add-account-close"]').trigger("click");
      expect(w.find('[data-testid="add-account-dialog"]').exists()).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("auto-closes the add-account dialog after QR confirmation and imports cookies inside it", async () => {
    seedTasksMocks([]);
    const loggedOut: AuthState = {
      ...authState,
      logged_in: false,
      uid: null,
      name: null,
      level: null,
      accounts: [],
    };
    const beta = { ...accounts[0], uid: "10002", name: "beta" };
    const loggedIn: AuthState = {
      ...loggedOut,
      logged_in: true,
      uid: "10002",
      name: "beta",
      accounts: [beta],
    };
    let current = loggedOut;
    mocks.authState.mockImplementation(async () => current);
    mocks.qrStart.mockResolvedValue({
      login_url: "https://passport.example/qr",
      qrcode_key: "KEY",
    });
    mocks.qrPoll.mockImplementation(async () => {
      current = loggedIn;
      return { status: "confirmed", uid: "10002", name: "beta" };
    });
    const w = mountView(TasksTab);
    await flushPromises();
    await w.get('[data-testid="add-account"]').trigger("click");
    await flushPromises();
    expect(w.get('[data-testid="account-count"]').text()).toContain("已登录 1 个账号");
    expect(toastText()).toContain("登录成功：beta");

    current = loggedOut;
    mocks.qrStart.mockReturnValue(new Promise(() => {}));
    await w.get('[data-testid="add-account"]').trigger("click");
    await flushPromises();
    expect(w.find('[data-testid="add-account-dialog"]').exists()).toBe(true);
    mocks.importCookies.mockImplementation(async () => {
      current = loggedIn;
      return { uid: "10002", name: "beta" };
    });
    await w.get('[data-testid="cookie-input"]').setValue("SESSDATA=sess; bili_jct=csrf");
    await w.get('[data-testid="import-cookie"]').trigger("click");
    await flushPromises();
    expect(mocks.importCookies).toHaveBeenCalledWith("SESSDATA=sess; bili_jct=csrf");
    expect(toastText()).toContain("已导入：beta");
    expect(w.find('[data-testid="add-account-dialog"]').exists()).toBe(false);
  });
});

describe("UpdateTab", () => {
  it("shows up-to-date and new release states", async () => {
    vi.useFakeTimers();
    try {
      mocks.update.mockResolvedValueOnce({ current: "0.1.0", update: null });
      const w = mountView(UpdateTab);
      await w.get('[data-testid="check-update"]').trigger("click");
      await flushPromises();
      expect(w.get('[data-testid="update-result"]').text()).toContain("已是最新版本");
      expect(w.get('[data-testid="check-update"]').text()).toContain("已检查");
      expect(toastText()).toContain("已是最新版本（0.1.0）");
      await vi.advanceTimersByTimeAsync(3000);
      await flushPromises();
      expect(w.get('[data-testid="check-update"]').text()).toContain("检查");

      mocks.update.mockResolvedValueOnce({
        current: "0.1.0",
        update: { tag_name: "v9.0.0", html_url: "u", body: "notes", assets: [] },
      });
      await w.get('[data-testid="check-update"]').trigger("click");
      await flushPromises();
      expect(w.get('[data-testid="update-result"]').text()).toContain("v9.0.0");
      expect(toastText()).toContain("发现新版本 v9.0.0");
    } finally {
      vi.useRealTimers();
    }
  });

  it("applies a new release and surfaces errors", async () => {
    vi.useFakeTimers();
    try {
      mocks.update.mockResolvedValue({
        current: "0.1.0",
        update: {
          version: "9.0.0",
          tag_name: "v9.0.0",
          name: "v9.0.0",
          html_url: "u",
          body: "notes",
          prerelease: false,
          published_at: "",
          assets: [],
        },
      });
      mocks.applyUpdate.mockResolvedValueOnce({
        ok: true,
        current: "0.1.0",
        version: "9.0.0",
        tag_name: "v9.0.0",
        replaced: ["btb-server", "web"],
        restarting: false,
        message: "已更新到 v9.0.0",
      });
      const w = mountView(UpdateTab);
      await w.get('[data-testid="check-update"]').trigger("click");
      await flushPromises();
      await w.get('[data-testid="apply-update"]').trigger("click");
      await flushPromises();
      expect(mocks.applyUpdate).toHaveBeenCalledWith("stable");
      expect(w.get('[data-testid="apply-update"]').text()).toContain("已更新");
      expect(toastText()).toContain("已更新到 v9.0.0");
      await vi.advanceTimersByTimeAsync(3000);
      await flushPromises();
      expect(w.get('[data-testid="apply-update"]').text()).toContain("立即更新");

      mocks.applyUpdate.mockRejectedValueOnce(
        new Error("有任务正在运行，请先停止所有运行中的任务后再更新。"),
      );
      await w.get('[data-testid="apply-update"]').trigger("click");
      await flushPromises();
      expect(mocks.applyUpdate).toHaveBeenCalledTimes(2);
      expect(toastText()).toContain("有任务正在运行");
      expect(w.get('[data-testid="apply-update"]').text()).toContain("立即更新");
    } finally {
      vi.useRealTimers();
    }
  });
});
