import { ref, type Ref } from "vue";

/** A previously queried or created activity, identified by its numeric id and display name. */
export interface ProjectHistoryEntry {
  project_id: number;
  project_name: string;
}

/** localStorage key holding recently used activities. */
export const PROJECT_HISTORY_KEY = "btb.history.projects";

const MAX_ITEMS = 20;

/** Checks whether an unknown parsed value is a valid project history entry. */
function isProjectEntry(value: unknown): value is ProjectHistoryEntry {
  if (typeof value !== "object" || value === null) return false;
  const record = value as Record<string, unknown>;
  return (
    typeof record.project_id === "number" &&
    Number.isInteger(record.project_id) &&
    record.project_id > 0 &&
    typeof record.project_name === "string" &&
    record.project_name.trim() !== ""
  );
}

/** Reads recent activities from localStorage, returning an empty list on failure. */
function readProjectHistory(): ProjectHistoryEntry[] {
  if (typeof localStorage === "undefined") return [];
  try {
    const raw = localStorage.getItem(PROJECT_HISTORY_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(isProjectEntry).map((entry) => ({
      project_id: entry.project_id,
      project_name: entry.project_name.trim(),
    }));
  } catch {
    return [];
  }
}

/** Persists recent activities to localStorage, ignoring storage failures. */
function writeProjectHistory(items: ProjectHistoryEntry[]) {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(PROJECT_HISTORY_KEY, JSON.stringify(items));
  } catch {
    // Storage may be unavailable or full; the list remains in-memory for this session.
  }
}

const items: Ref<ProjectHistoryEntry[]> = ref(readProjectHistory());

/** Adds or updates an activity at the front of the recent-projects list, capping its size. */
function add(entry: { project_id: number; project_name: string }) {
  if (!Number.isInteger(entry.project_id) || entry.project_id <= 0) return;
  const project_name = entry.project_name.trim();
  if (!project_name) return;
  const updated = [
    { project_id: entry.project_id, project_name },
    ...items.value.filter((item) => item.project_id !== entry.project_id),
  ].slice(0, MAX_ITEMS);
  items.value = updated;
  writeProjectHistory(updated);
}

/** Removes one activity from the recent-projects list by project id. */
function remove(projectId: number) {
  const updated = items.value.filter((item) => item.project_id !== projectId);
  if (updated.length === items.value.length) return;
  items.value = updated;
  writeProjectHistory(updated);
}

/** Clears all recent activities. */
function clear() {
  items.value = [];
  writeProjectHistory([]);
}

/** Returns the shared reactive recent-projects store. */
export function useProjectHistory() {
  return { items, add, remove, clear };
}

/** Reloads the project history store from localStorage so tests can start cleanly. */
export function resetProjectHistory() {
  items.value = readProjectHistory();
}
