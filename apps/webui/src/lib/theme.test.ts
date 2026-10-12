import { mount } from "@vue/test-utils";
import { describe, expect, it } from "vite-plus/test";
import { defineComponent, h, nextTick } from "vue";
import { useTheme } from "./theme.ts";

describe("useTheme", () => {
  it("defaults to auto and cycles auto → dark → light, writing data-theme", async () => {
    localStorage.clear();
    let t!: ReturnType<typeof useTheme>;
    mount(defineComponent({ setup: () => ((t = useTheme()), () => h("div")) }));
    expect(t.mode.value).toBe("auto");
    t.next();
    await nextTick();
    expect(t.mode.value).toBe("dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    t.next();
    await nextTick();
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(localStorage.getItem("btb-theme")).toBe("light");
    expect(t.label.value).toBe("浅色");
  });
});
