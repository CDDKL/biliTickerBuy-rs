import { computed, ref, type Ref } from "vue";

/** Prefix used for all locally persisted history entries. */
export const HISTORY_PREFIX = "btb.history.";

const stores = new Map<string, Ref<string[]>>();

/** Reads a history list from localStorage, returning an empty list on failure. */
function readHistory(key: string): string[] {
  if (!key || typeof localStorage === "undefined") return [];
  try {
    const raw = localStorage.getItem(HISTORY_PREFIX + key);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((item): item is string => typeof item === "string" && item.length > 0);
  } catch {
    return [];
  }
}

/** Persists a history list to localStorage, ignoring storage failures. */
function writeHistory(key: string, items: string[]) {
  if (!key || typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(HISTORY_PREFIX + key, JSON.stringify(items));
  } catch {
    // Storage may be unavailable or full; history remains in-memory for this session.
  }
}

/** Returns the shared reactive history store for a field key. */
export function useHistory(key: string, max = 20) {
  let store = stores.get(key);
  if (!store) {
    store = ref<string[]>(readHistory(key));
    stores.set(key, store);
  }
  const items = store;

  /** Adds a non-empty value to the front of history, deduplicating and capping size. */
  function add(value: string) {
    const next = value.trim();
    if (!next) return;
    const updated = [next, ...items.value.filter((item) => item !== next)].slice(0, max);
    items.value = updated;
    writeHistory(key, updated);
  }

  /** Removes one value from history. */
  function remove(value: string) {
    const updated = items.value.filter((item) => item !== value);
    if (updated.length === items.value.length) return;
    items.value = updated;
    writeHistory(key, updated);
  }

  /** Clears all history entries for this field. */
  function clear() {
    items.value = [];
    writeHistory(key, []);
  }

  return {
    items,
    latest: computed(() => items.value[0] ?? ""),
    add,
    remove,
    clear,
  };
}

/** Drops in-memory history stores so tests can start from a clean localStorage state. */
export function resetHistoryStores() {
  stores.clear();
}
