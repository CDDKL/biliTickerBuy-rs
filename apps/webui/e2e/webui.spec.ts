import { expect, test } from "./fixtures.ts";

test.describe.configure({ mode: "serial" });

const tab = (name: string) => `role=tab[name="${name}"]`;

test("theme: first visit follows system, toggles dark/light", async ({ page }) => {
  await page.emulateMedia({ colorScheme: "light" });
  await page.goto("/");
  const html = page.locator("html");
  await expect(html).toHaveAttribute("data-theme", "light");

  await page.evaluate(() => localStorage.clear());
  await page.emulateMedia({ colorScheme: "dark" });
  await page.reload();
  await expect(html).toHaveAttribute("data-theme", "dark");
  const bg = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const dark = await bg();
  await page.getByTestId("theme-toggle").click(); // dark → light
  await expect(html).toHaveAttribute("data-theme", "light");
  expect(await bg()).not.toBe(dark);
  await page.reload();
  await expect(html).toHaveAttribute("data-theme", "light");
  await page.getByTestId("theme-toggle").click(); // light → dark
  await expect(html).toHaveAttribute("data-theme", "dark");
});

test("login → add task → task card → log dialog → edit → export → delete", async ({
  page,
  blockedRequests,
}) => {
  await page.goto("/");
  await expect(page.getByTestId("login-state")).toHaveText("未登录");
  await page.getByRole("button", { name: "添加账号" }).click();
  await expect(page.getByTestId("login-state")).toHaveCount(0);
  await expect(page.getByTestId("account-count")).toContainText("已登录 1 个账号");
  const infoRow = page.getByTestId("info-row");
  await expect(infoRow.getByTestId("account-count")).toBeVisible();
  await expect(infoRow.getByTestId("contact-phone")).toBeVisible();
  const accountBox = await infoRow.getByTestId("account-count").boundingBox();
  const phoneBox = await infoRow.getByTestId("contact-phone").boundingBox();
  expect(accountBox).not.toBeNull();
  expect(phoneBox).not.toBeNull();
  expect(Math.abs(accountBox!.y - phoneBox!.y)).toBeLessThan(4);
  expect(accountBox!.x).toBeLessThan(phoneBox!.x);
  const infoBox = await infoRow.boundingBox();
  const toolbar = page.getByTestId("tasks-toolbar");
  await expect(toolbar.getByTestId("refresh-tasks")).toBeVisible();
  await expect(toolbar).toContainText("时间源");
  const toolbarBox = await toolbar.boundingBox();
  expect(infoBox).not.toBeNull();
  expect(toolbarBox).not.toBeNull();
  expect(toolbarBox!.y).toBeGreaterThan(infoBox!.y);

  await page.getByTestId("account-count").click();
  const listDialog = page.getByTestId("account-list-dialog");
  const listClose = page.getByTestId("account-list-close");
  const dialogBox = await listDialog.boundingBox();
  const closeBox = await listClose.boundingBox();
  expect(dialogBox).not.toBeNull();
  expect(closeBox).not.toBeNull();
  expect(closeBox!.x + closeBox!.width).toBeGreaterThan(dialogBox!.x + dialogBox!.width - 64);
  expect(closeBox!.y).toBeLessThan(dialogBox!.y + 32);
  await listClose.click();
  await expect(listDialog).toHaveCount(0);

  await expect(page.getByRole("button", { name: "切换", exact: true })).toHaveCount(0);
  await expect(page.locator(tab("生成配置"))).toHaveCount(0);
  await expect(page.locator(tab("操作抢票"))).toHaveCount(0);

  await page.getByTestId("add-task").click();
  const dialog = page.getByTestId("task-dialog");
  await expect(dialog).toBeVisible();
  await expect(page.getByTestId("task-account-select")).toContainText("UID 10001");
  await page
    .getByTestId("project-input")
    .fill("https://show.bilibili.com/platform/detail.html?id=77");
  await page.getByTestId("project-query").click();
  await expect(dialog.getByText("BW 2026")).toBeVisible();
  await expect(page.getByTestId("ticket-select")).toContainText("Day1 - VIP - ￥100");
  await page.getByLabel("张三", { exact: true }).check();
  await page.getByTestId("buyer-name").fill("张三");
  await page.getByTestId("buyer-tel").fill("13800000000");
  await page.getByTestId("time-start").fill("not a time");
  await expect(page.getByTestId("task-submit")).toBeDisabled();
  await page.getByTestId("time-start").fill("");
  await page.getByTestId("task-submit").click();
  await expect(dialog).toHaveCount(0);

  const card = page.getByTestId("task-card");
  await expect(card).toHaveCount(1);
  await expect(page.getByTestId("tasks").getByTestId("add-task")).toBeVisible();
  const tasksBox = await page.getByTestId("tasks").boundingBox();
  expect(tasksBox).not.toBeNull();
  expect(tasksBox!.y).toBeGreaterThan(toolbarBox!.y);
  await expect(card).toContainText("BW 2026");
  await expect(card.locator('[data-status="success"]')).toBeVisible({ timeout: 30_000 });
  await expect(card.getByAltText("支付二维码")).toBeVisible();

  // Clicking the card body opens its live log dialog.
  await card.getByTestId("task-activity-name").click();
  const logDialog = page.getByTestId("task-log-dialog");
  await expect(logDialog).toBeVisible();
  await expect(page.getByTestId("task-log-state")).toHaveText("实时");
  await expect(logDialog).toContainText("[100009] 库存不足");
  await expect(logDialog).toContainText("任务结束：success");
  await page.getByTestId("task-log-close").click();
  await expect(logDialog).toHaveCount(0);

  // Card actions: edit and restart sit on the card; export and delete stay in the menu.
  await card.getByTestId("task-menu").click();
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    page.getByTestId("export-task").click(),
  ]);
  expect(download.suggestedFilename()).toMatch(/\.json$/);

  await card.getByTestId("edit-task").click();
  await expect(dialog).toBeVisible();
  await expect(page.getByTestId("buyer-name")).toHaveValue("张三");
  await page.getByTestId("buyer-name").fill("李四");
  await page.getByTestId("task-submit").click();
  await expect(dialog).toHaveCount(0);
  await expect(card.locator('[data-status="idle"]')).toBeVisible();
  await expect(card.getByTestId("task-buyer")).toHaveText("李四");

  await card.getByTestId("start-task").click();
  await expect(card.locator('[data-status="success"]')).toBeVisible({ timeout: 30_000 });

  await card.getByTestId("task-menu").click();
  await page.getByTestId("delete-task").click();
  await expect(page.getByTestId("task-card")).toHaveCount(0);
  const empty = page.getByTestId("empty-tasks");
  await expect(empty).toBeVisible();
  await expect(empty.getByTestId("add-task")).toBeVisible();
  await expect(empty.getByTestId("empty-tasks-text")).toHaveText("还没有任务，请添加");
  const emptyButtonBox = await empty.getByTestId("add-task").boundingBox();
  const emptyTextBox = await empty.getByTestId("empty-tasks-text").boundingBox();
  expect(emptyButtonBox).not.toBeNull();
  expect(emptyTextBox).not.toBeNull();
  expect(emptyTextBox!.y).toBeGreaterThan(emptyButtonBox!.y);

  await page.locator(tab("日志")).click();
  const log = page.getByTestId("log");
  await expect(page.getByTestId("log-state")).toHaveText("实时");
  await expect(log).toContainText("[100009] 库存不足");
  await expect(log).toContainText("任务结束：success");
  await page.getByPlaceholder("搜索日志").fill("库存");
  await expect(log.getByTestId("log-line")).toHaveCount(1);
  expect(blockedRequests).toEqual([]);
});

test("settings persist across reloads", async ({ page }) => {
  await page.goto("/");
  const settingsLoaded = page.waitForResponse(
    (response) => response.url().includes("/api/settings") && response.request().method() === "GET",
  );
  await page.locator(tab("推送设置")).click();
  await settingsLoaded;
  await page.getByTestId("setting-barkToken").fill("e2e-token");
  await page.getByTestId("setting-notifyRetries").fill("1");
  await page.getByTestId("save-settings").click();
  await expect(page.getByTestId("save-settings")).toContainText("已保存");
  await expect(page.getByTestId("save-settings")).toBeDisabled();
  await page.reload();
  await page.locator(tab("推送设置")).click();
  await expect(page.getByTestId("setting-barkToken")).toHaveValue("e2e-token");
  await expect(page.getByTestId("setting-notifyRetries")).toHaveValue("1");
});

test("detaches hidden password fields when leaving the settings tab", async ({
  page,
  blockedRequests,
}) => {
  await page.goto("/");
  await expect(page.locator('input[type="password"]')).toHaveCount(0);

  const settingsLoaded = page.waitForResponse(
    (response) => response.url().includes("/api/settings") && response.request().method() === "GET",
  );
  await page.locator(tab("推送设置")).click();
  await settingsLoaded;
  await expect(page.locator('input[type="password"]')).toHaveCount(5);
  await page.getByTestId("setting-barkToken").fill("keep-alive-draft");

  await page.locator(tab("抢票任务")).click();
  await expect(page.locator('input[type="password"]')).toHaveCount(0);

  await page.locator(tab("推送设置")).click();
  await expect(page.getByTestId("setting-barkToken")).toHaveValue("keep-alive-draft");
  expect(blockedRequests).toEqual([]);
});

test("update check and problems tab", async ({ page }) => {
  await page.goto("/");
  await page.locator(tab("检查更新")).click();
  await expect(page).toHaveURL(/\/update$/);
  await expect(page.locator('section[data-tab="update"]')).toBeVisible();
  await page.goBack();
  await expect(page).toHaveURL(/\/tasks$/);
  await expect(page.locator('section[data-tab="tasks"]')).toBeVisible();
  await page.goForward();
  await expect(page).toHaveURL(/\/update$/);
  await expect(page.locator('section[data-tab="update"]')).toBeVisible();
  await page.getByTestId("check-update").click();
  await expect(page.getByTestId("update-result")).toContainText("v9.0.0");
  await page.locator(tab("常见问题")).click();
  await expect(page).toHaveURL(/\/problems$/);
  await expect(page.getByText("使用不同的多个账号抢票可以提高成功率。")).toBeVisible();
  await page.goto("/proxy");
  await expect(page).toHaveURL(/\/proxy$/);
  await expect(page.locator('section[data-tab="proxy"]')).toBeVisible();
});

test("header tabs collapse into the overflow menu without wrapping", async ({
  page,
  blockedRequests,
}) => {
  await page.setViewportSize({ width: 560, height: 720 });
  await page.goto("/");

  const overflowTrigger = page.getByTestId("tabs-overflow-menu");
  await expect(overflowTrigger).toBeVisible();
  const visibleTabs = page.locator('[role="tab"]:visible');
  const visibleCount = await visibleTabs.count();
  expect(visibleCount).toBeGreaterThan(0);
  expect(visibleCount).toBeLessThan(6);

  const triggerBox = await overflowTrigger.boundingBox();
  const firstTabBox = await visibleTabs.first().boundingBox();
  expect(triggerBox).not.toBeNull();
  expect(firstTabBox).not.toBeNull();
  const rowCenter = firstTabBox!.y + firstTabBox!.height / 2;
  expect(Math.abs(triggerBox!.y + triggerBox!.height / 2 - rowCenter)).toBeLessThan(4);
  for (let index = 0; index < visibleCount; index++) {
    const box = await visibleTabs.nth(index).boundingBox();
    expect(box).not.toBeNull();
    expect(Math.abs(box!.y + box!.height / 2 - rowCenter)).toBeLessThan(4);
  }

  await overflowTrigger.click();
  await page.getByRole("menuitem", { name: "常见问题" }).click();
  await expect(page).toHaveURL(/\/problems$/);
  await expect(page.locator('section[data-tab="problems"]')).toBeVisible();
  await expect(overflowTrigger).toHaveAttribute("aria-label", "更多标签页（当前标签在菜单中）");
  expect(blockedRequests).toEqual([]);
});

test("closes the task modal after querying a multi-date project", async ({
  page,
  blockedRequests,
}) => {
  await page.route("**/api/auth/state", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({
        logged_in: true,
        uid: "10001",
        name: "e2e-user",
        level: 6,
        accounts: [{ uid: "10001", name: "e2e-user", face: "", level: 6, is_vip: false }],
        phone: "",
      }),
    }),
  );
  await page.route("**/api/tasks", (route) =>
    route.fulfill({ contentType: "application/json", body: "[]" }),
  );
  await page.route("**/api/time", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({ timeoffset: 0, source: "mock" }),
    }),
  );
  await page.route("**/api/project**", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({
        project_id: 77,
        project_name: "BW 2026",
        project_url: "https://show.bilibili.com/platform/detail.html?id=77",
        username: "e2e-user",
        phone: "",
        is_hot_project: false,
        sales_dates: ["", "2026-06-01", "2026-06-02", "2026-06-03"],
        selected_date: null,
        ticket_options: [
          {
            id: 9,
            price: 10000,
            desc: "VIP",
            display: "Day1 - VIP - ￥100",
            screen: "Day1",
            screen_id: 5,
            project_id: 77,
            sale_status: "",
          },
        ],
        buyers: [{ name: "张三" }],
        addresses: [
          {
            id: 1,
            name: "张三",
            phone: "13800000000",
            prov: "上海",
            city: "",
            area: "",
            addr: "x路",
          },
        ],
      }),
    }),
  );

  await page.goto("/");
  await page.getByTestId("add-task").click();
  const dialog = page.getByTestId("task-dialog");
  await expect(page.getByTestId("project-input")).toHaveValue("");
  await page.getByTestId("project-input").fill("77");
  await page.getByTestId("project-query").click();
  await expect(dialog.getByText("BW 2026")).toBeVisible();
  await page.getByTestId("date-select").click();
  await expect(page.getByRole("option", { name: "2026-06-02" })).toBeVisible();
  await expect(page.getByRole("option")).toHaveCount(4);
  await page.keyboard.press("Escape");
  await page.getByTestId("task-close").click();
  await expect(dialog).toHaveCount(0);

  await page.getByTestId("add-task").click();
  await expect(page.getByTestId("project-input")).toHaveValue("77");
  await expect(dialog.getByText("BW 2026")).toBeVisible();
  await page.getByTestId("project-input").click();
  const projectOption = page.getByTestId("history-option").filter({ hasText: "BW 2026（ID 77）" });
  await expect(projectOption).toBeVisible();
  await expect(page.getByTestId("history-dropdown")).not.toContainText("https://");
  await page.getByTestId("task-clear").click();
  await expect(dialog.getByText("BW 2026")).toHaveCount(0);
  await expect(page.getByTestId("project-input")).toHaveValue("");
  await page.getByTestId("project-input").click();
  await expect(projectOption).toBeVisible();
  await projectOption.click();
  await expect(page.getByTestId("project-input")).toHaveValue("77");
  await page.getByTestId("project-query").click();
  await expect(dialog.getByText("BW 2026")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  expect(blockedRequests).toEqual([]);
});

test("task modal Clash proxy toggle persists through drafts and edit payloads", async ({
  page,
  blockedRequests,
}) => {
  const idleTask = {
    id: 1,
    name: "task-1.json",
    account_uid: "10001",
    account_name: "e2e-user",
    project_input: "77",
    date: null,
    project_id: 77,
    project_url: "https://show.bilibili.com/platform/detail.html?id=77",
    project_name: "BW 2026",
    ticket_display: "Day1 - VIP - ￥100",
    sale_start: "",
    ticket_index: 0,
    buyer_indices: [0],
    address_index: 0,
    buyer: "张三",
    tel: "13800000000",
    time_start: "",
    interval_ms: 1000,
    retry_limit: 20,
    max_rounds: null,
    notify: true,
    prearm: false,
    use_clash_proxy: true,
    clash_proxy_url: "http://127.0.0.1:7891",
    created_at: 0,
    updated_at: 0,
    status: "idle",
    result: null,
  };
  let tasks = [idleTask];
  const captured: {
    created: Record<string, unknown> | null;
    updated: Record<string, unknown> | null;
  } = { created: null, updated: null };

  await page.route("**/api/auth/state", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({
        logged_in: true,
        uid: "10001",
        name: "e2e-user",
        level: 6,
        accounts: [{ uid: "10001", name: "e2e-user", face: "", level: 6, is_vip: false }],
        phone: "",
      }),
    }),
  );
  await page.route("**/api/time", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({ timeoffset: 0, source: "mock" }),
    }),
  );
  await page.route("**/api/project**", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({
        project_id: 77,
        project_name: "BW 2026",
        project_url: "https://show.bilibili.com/platform/detail.html?id=77",
        username: "e2e-user",
        phone: "",
        is_hot_project: false,
        sales_dates: [""],
        selected_date: null,
        ticket_options: [
          {
            id: 9,
            price: 10000,
            desc: "VIP",
            display: "Day1 - VIP - ￥100",
            screen: "Day1",
            screen_id: 5,
            project_id: 77,
            sale_status: "",
          },
        ],
        buyers: [{ name: "张三" }],
        addresses: [
          {
            id: 1,
            name: "张三",
            phone: "13800000000",
            prov: "上海",
            city: "",
            area: "",
            addr: "x路",
          },
        ],
      }),
    }),
  );
  await page.route("**/api/tasks/1", (route) => {
    if (route.request().method() !== "PUT") return route.fallback();
    captured.updated = route.request().postDataJSON() as Record<string, unknown>;
    const body = { ...tasks[0], ...captured.updated, status: "idle", result: null };
    tasks = [body];
    return route.fulfill({ contentType: "application/json", body: JSON.stringify(body) });
  });
  await page.route("**/api/tasks", (route) => {
    if (route.request().method() === "POST") {
      captured.created = route.request().postDataJSON() as Record<string, unknown>;
      const body = { ...tasks[0], ...captured.created, id: 2, status: "running", result: null };
      tasks = [body];
      return route.fulfill({
        contentType: "application/json",
        body: JSON.stringify({ task_ids: [2], task: body }),
      });
    }
    return route.fulfill({ contentType: "application/json", body: JSON.stringify(tasks) });
  });

  await page.goto("/");
  const card = page.getByTestId("task-card");
  await expect(card).toHaveCount(1);

  // Edit mode prefills the saved toggle and sends the toggled-off value.
  await card.getByTestId("edit-task").click();
  const dialog = page.getByTestId("task-dialog");
  const toggle = page.getByTestId("use-clash-proxy");
  await expect(dialog).toContainText("使用 Clash 节点独立出口（每个账号固定独立端口）");
  await expect(toggle).toBeChecked();
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  await page.getByTestId("task-submit").click();
  await expect(dialog).toHaveCount(0);
  expect(captured.updated?.use_clash_proxy).toBe(false);

  // Add mode toggles on, survives close/reopen via the cached draft, and posts true.
  await page.getByTestId("add-task").click();
  await page.getByTestId("project-input").fill("77");
  await page.getByTestId("project-query").click();
  await expect(dialog.getByText("BW 2026")).toBeVisible();
  await page.getByLabel("张三", { exact: true }).check();
  await page.getByTestId("buyer-name").fill("张三");
  await page.getByTestId("buyer-tel").fill("13800000000");
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(toggle).toBeChecked();
  await page.getByTestId("task-cancel").click();
  await expect(dialog).toHaveCount(0);
  await page.getByTestId("add-task").click();
  await expect(page.getByTestId("project-input")).toHaveValue("77");
  await expect(toggle).toBeChecked();
  await page.getByTestId("task-submit").click();
  await expect(dialog).toHaveCount(0);
  expect(captured.created?.use_clash_proxy).toBe(true);
  expect(captured.created?.project_id).toBe(77);
  expect(blockedRequests).toEqual([]);
});

test("shows shared proxy-exit and shared-account warnings with mocked tasks", async ({
  page,
  blockedRequests,
}) => {
  const task = (id: number) => ({
    id,
    name: `task-${id}.json`,
    account_uid: "10001",
    account_name: "e2e-user",
    project_input: "77",
    date: null,
    project_id: 77,
    project_url: "https://show.bilibili.com/platform/detail.html?id=77",
    project_name: "BW 2026",
    ticket_display: "Day1 - VIP - ￥100",
    sale_start: "",
    ticket_index: 0,
    buyer_indices: [0],
    address_index: 0,
    buyer: "张三",
    tel: "13800000000",
    time_start: "",
    interval_ms: 1000,
    retry_limit: 20,
    max_rounds: null,
    notify: true,
    prearm: false,
    use_clash_proxy: false,
    clash_proxy_url: null,
    created_at: 0,
    updated_at: 0,
    status: "idle",
    result: null,
  });
  await page.route("**/api/auth/state", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({
        logged_in: true,
        uid: "10001",
        name: "e2e-user",
        level: 6,
        accounts: [{ uid: "10001", name: "e2e-user", face: "", level: 6, is_vip: false }],
        phone: "",
      }),
    }),
  );
  await page.route("**/api/time", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({ timeoffset: 0, source: "mock" }),
    }),
  );
  await page.route("**/api/settings", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify({
        https_proxy: "",
        proxyIncludeDirect: true,
        proxyAssignmentStrategy: "balanced",
        clashProxyMaxPorts: 3,
      }),
    }),
  );
  await page.route("**/api/tasks", (route) =>
    route.fulfill({
      contentType: "application/json",
      body: JSON.stringify([task(1), task(2)]),
    }),
  );

  await page.goto("/");
  await expect(page.getByTestId("task-card")).toHaveCount(2);
  const proxyWarning = page.getByTestId("task-proxy-exit-warning");
  await expect(proxyWarning).toContainText("本地直连出口");
  await expect(proxyWarning).toContainText("风控限流");
  const accountWarning = page.getByTestId("task-same-account-warning");
  await expect(accountWarning).toContainText("同一账号");
  await expect(accountWarning).toContainText("即使使用不同 IP");

  await page.getByTestId("add-task").click();
  const dialog = page.getByTestId("task-dialog");
  await expect(dialog.getByTestId("modal-same-account-warning")).toContainText(
    "当前任务与任务 #1、#2",
  );
  await expect(dialog.getByTestId("modal-proxy-exit-warning")).toContainText("本地直连出口");
  await page.getByTestId("use-clash-proxy").click();
  await expect(dialog.getByTestId("clash-port-hint")).toContainText("最多使用 3 个节点端口");
  expect(blockedRequests).toEqual([]);
});
