import { expect, test } from "./fixtures.ts";

test.describe.configure({ mode: "serial" });

const tab = (name: string) => `role=tab[name="${name}"]`;

test("theme: dark first, toggles to light", async ({ page }) => {
  await page.goto("/");
  const html = page.locator("html");
  await expect(html).toHaveAttribute("data-theme", "dark");
  const bg = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  const dark = await bg();
  await page.getByTestId("theme-toggle").click(); // auto → dark
  await page.getByTestId("theme-toggle").click(); // dark → light
  await expect(html).toHaveAttribute("data-theme", "light");
  expect(await bg()).not.toBe(dark);
  await page.reload();
  await expect(html).toHaveAttribute("data-theme", "light");
});

test("login → config → buy → live log", async ({ page, blockedRequests }) => {
  await page.goto("/");
  await expect(page.getByTestId("login-state")).toHaveText("未登录");
  await page.getByRole("button", { name: "扫码登录" }).click();
  await expect(page.getByTestId("login-state")).toContainText("e2e-user");

  await page
    .getByTestId("project-input")
    .fill("https://show.bilibili.com/platform/detail.html?id=77");
  await page.getByRole("button", { name: "查询" }).click();
  await expect(page.getByText("BW 2026")).toBeVisible();
  await expect(page.getByTestId("ticket-select")).toContainText("Day1 - VIP - ￥100");
  await page.getByLabel("张三（身份证）").check();
  await page.getByTestId("buyer-name").fill("张三");
  await page.getByTestId("buyer-tel").fill("13800000000");
  await page.getByTestId("generate").click();
  await expect(page.getByTestId("generated")).toContainText("实名：张三（身份证）");

  await page.locator(tab("操作抢票")).click();
  const go = page.locator('[data-tab="go"]');
  await go.getByRole("button", { name: "刷新列表" }).click();
  await go.locator('tbody input[type="checkbox"]').first().check();
  await go.getByTestId("time-start").fill("not a time");
  await expect(go.getByTestId("start")).toBeDisabled();
  await go.getByTestId("time-start").fill("");
  await go.getByTestId("start").click();
  await expect(go.locator('[data-status="success"]')).toBeVisible({ timeout: 30_000 });
  await expect(go.getByAltText("支付二维码")).toBeVisible();

  await page.locator(tab("日志")).click();
  const log = page.getByTestId("log");
  await expect(page.getByTestId("log-state")).toHaveText("实时");
  await expect(log).toContainText("[100009] 库存不足");
  await expect(log).toContainText("任务结束：success");
  await page.getByPlaceholder("搜索日志").fill("库存");
  await expect(log.locator("div")).toHaveCount(1);
  expect(blockedRequests).toEqual([]);
});

test("settings persist across reloads", async ({ page }) => {
  await page.goto("/");
  await page.locator(tab("推送设置")).click();
  await page.getByTestId("setting-barkToken").fill("e2e-token");
  await page.getByTestId("setting-notifyRetries").fill("1");
  await page.getByTestId("save-settings").click();
  await expect(page.getByRole("status").filter({ hasText: "已保存" })).toBeVisible();
  await page.reload();
  await page.locator(tab("推送设置")).click();
  await expect(page.getByTestId("setting-barkToken")).toHaveValue("e2e-token");
  await expect(page.getByTestId("setting-notifyRetries")).toHaveValue("1");
});

test("update check and problems tab", async ({ page }) => {
  await page.goto("/");
  await page.locator(tab("检查更新")).click();
  await page.getByTestId("check-update").click();
  await expect(page.getByTestId("update-result")).toContainText("v9.0.0");
  await page.locator(tab("常见问题")).click();
  await expect(page.getByText("使用不同的多个账号抢票可以提高成功率。")).toBeVisible();
});
