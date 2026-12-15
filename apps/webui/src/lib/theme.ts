import { useColorMode, useCycleList } from "@vueuse/core";
import { computed, watch } from "vue";

export type ThemeMode = "auto" | "dark" | "light";
export const THEME_MODES: ThemeMode[] = ["auto", "dark", "light"];

/**
 * Dark-first theme; `auto` follows prefers-color-scheme.
 * Writes `data-theme` for app tests and toggles the `.dark` class used by Nuxt UI.
 */
export function useTheme() {
  const mode = useColorMode({
    attribute: "data-theme",
    storageKey: "btb-theme",
    initialValue: "auto",
    emitAuto: true,
  });
  const { state, next } = useCycleList(THEME_MODES, {
    initialValue: mode.store.value as ThemeMode,
  });
  watch(state, (v) => (mode.value = v));

  /** Keeps Tailwind's `.dark` class in sync with the resolved color mode. */
  const syncDarkClass = (resolved: string) => {
    document.documentElement.classList.toggle("dark", resolved !== "light");
  };
  watch(mode.state, syncDarkClass, { immediate: true });

  const label = computed(() => ({ auto: "跟随系统", dark: "深色", light: "浅色" })[state.value]);
  return { mode: state, resolved: mode.state, next, label };
}
