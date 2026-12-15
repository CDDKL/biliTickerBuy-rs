import { createMemoryHistory } from "vue-router";
import { describe, expect, it } from "vite-plus/test";
import { createAppRouter, resolveTabId, tabs } from "./router.ts";

describe("router", () => {
  it("maps each tab to its own path and redirects root or unknown paths to tasks", async () => {
    const router = createAppRouter(createMemoryHistory());
    await router.push("/");
    await router.isReady();
    expect(router.currentRoute.value.name).toBe("tasks");

    for (const tab of tabs) {
      await router.push(tab.path);
      expect(router.currentRoute.value.name).toBe(tab.id);
      expect(router.currentRoute.value.meta.tab).toBe(tab.id);
    }

    await router.push("/unknown-path");
    expect(router.currentRoute.value.name).toBe("tasks");
    expect(resolveTabId("proxy")).toBe("proxy");
    expect(resolveTabId("missing")).toBe("tasks");
  });
});
