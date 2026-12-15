import { useColorMode } from "@vueuse/core";
import { computed, watch } from "vue";

export type ThemeMode = "dark" | "light";

/**
 * Resolves the first-visit theme from persisted storage, falling back to the
 * operating system's `prefers-color-scheme` setting.
 */
function initialThemeMode(): ThemeMode {
  try {
    const stored = window.localStorage.getItem("btb-theme");
    if (stored === "dark" || stored === "light") return stored;
  } catch {
    // Ignore storage errors (for example in restricted browser contexts).
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
}

/**
 * Theme that follows the OS preference on first visit, then toggles explicitly
 * between dark and light. Writes `data-theme` for app tests and toggles the
 * `.dark` class used by Nuxt UI.
 */
export function useTheme() {
  const mode = useColorMode<ThemeMode>({
    attribute: "data-theme",
    storageKey: "btb-theme",
    initialValue: initialThemeMode,
    emitAuto: false,
  });

  /** Resolved light or dark theme exposed to the UI. */
  const state = computed<ThemeMode>({
    get: () => (mode.state.value === "light" ? "light" : "dark"),
    set: (value) => {
      mode.value = value;
    },
  });

  /** Switches between dark and light themes. */
  function toggle() {
    state.value = state.value === "dark" ? "light" : "dark";
  }

  /** Keeps Tailwind's `.dark` class in sync with the resolved color mode. */
  const syncDarkClass = (resolved: string) => {
    document.documentElement.classList.toggle("dark", resolved !== "light");
  };
  watch(mode.state, syncDarkClass, { immediate: true });

  const label = computed(() => (state.value === "dark" ? "深色" : "浅色"));
  return { mode: state, resolved: mode.state, toggle, label };
}
