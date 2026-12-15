import { mount } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vite-plus/test";
import { defineComponent, h, nextTick } from "vue";
import { useTheme } from "./theme.ts";

/** Stubs `matchMedia` so the OS color-scheme query returns the requested preference. */
function mockSystemTheme(dark: boolean) {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: (query: string) => ({
      matches: query.includes("dark") ? dark : !dark,
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }),
  });
}

/** Mounts a component that owns a `useTheme` instance and returns it with the wrapper. */
function mountTheme() {
  let theme!: ReturnType<typeof useTheme>;
  const wrapper = mount(
    defineComponent({
      setup: () => {
        theme = useTheme();
        return () => h("div");
      },
    }),
  );
  return { theme, wrapper };
}

afterEach(() => {
  localStorage.clear();
});

describe("useTheme", () => {
  it("follows the system preference on first visit and toggles dark ↔ light", async () => {
    mockSystemTheme(true);
    const { theme, wrapper } = mountTheme();
    expect(theme.mode.value).toBe("dark");
    expect(theme.label.value).toBe("深色");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");

    theme.toggle();
    await nextTick();
    expect(theme.mode.value).toBe("light");
    expect(theme.label.value).toBe("浅色");
    expect(document.documentElement.getAttribute("data-theme")).toBe("light");
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    expect(localStorage.getItem("btb-theme")).toBe("light");

    theme.toggle();
    await nextTick();
    expect(theme.mode.value).toBe("dark");
    expect(document.documentElement.getAttribute("data-theme")).toBe("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    wrapper.unmount();
  });

  it("uses the stored preference over a different system theme", () => {
    mockSystemTheme(true);
    localStorage.setItem("btb-theme", "light");
    const { theme, wrapper } = mountTheme();
    expect(theme.mode.value).toBe("light");
    expect(theme.label.value).toBe("浅色");
    wrapper.unmount();
  });
});
