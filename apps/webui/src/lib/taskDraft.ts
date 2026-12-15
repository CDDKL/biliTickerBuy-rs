import type { PurchaseContext } from "./api.ts";

/** localStorage key holding the cached add-task form draft. */
export const TASK_DRAFT_KEY = "btb.task-draft.add";

/** Form values persisted for the add-task modal between openings. */
export interface TaskDraftCache {
  accountUid: string;
  projectInput: string;
  date: string;
  ctx: PurchaseContext | null;
  ticketIndex: number | null;
  buyerIdx: string[];
  addressIndex: number;
  buyer: string;
  tel: string;
  timeStart: string;
  intervalMs: number | string;
  retryLimit: number | string;
  maxRounds: number | string | null;
  prearm: boolean;
  notify: boolean;
  useClashProxy: boolean;
}

/** Checks whether an unknown JSON value is a plain record object. */
function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Checks whether an unknown value is a finite number or numeric input string. */
function isNumberInput(value: unknown): value is number | string {
  return (typeof value === "number" && Number.isFinite(value)) || typeof value === "string";
}

/** Checks whether an unknown value matches the queried purchase context shape. */
function isPurchaseContext(value: unknown): value is PurchaseContext {
  if (!isRecord(value)) return false;
  return (
    typeof value.project_id === "number" &&
    typeof value.project_name === "string" &&
    Array.isArray(value.ticket_options) &&
    Array.isArray(value.buyers) &&
    Array.isArray(value.addresses)
  );
}

/** Reads the cached add-task draft, returning null when absent or malformed. */
export function readTaskDraft(): TaskDraftCache | null {
  if (typeof localStorage === "undefined") return null;
  try {
    const raw = localStorage.getItem(TASK_DRAFT_KEY);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed)) return null;
    if (
      typeof parsed.accountUid !== "string" ||
      typeof parsed.projectInput !== "string" ||
      typeof parsed.date !== "string" ||
      (parsed.ctx !== null && !isPurchaseContext(parsed.ctx)) ||
      (parsed.ticketIndex !== null && typeof parsed.ticketIndex !== "number") ||
      !Array.isArray(parsed.buyerIdx) ||
      !parsed.buyerIdx.every((item) => typeof item === "string") ||
      typeof parsed.addressIndex !== "number" ||
      typeof parsed.buyer !== "string" ||
      typeof parsed.tel !== "string" ||
      typeof parsed.timeStart !== "string" ||
      !isNumberInput(parsed.intervalMs) ||
      !isNumberInput(parsed.retryLimit) ||
      (parsed.maxRounds !== null && !isNumberInput(parsed.maxRounds)) ||
      typeof parsed.prearm !== "boolean" ||
      typeof parsed.notify !== "boolean" ||
      (parsed.useClashProxy !== undefined && typeof parsed.useClashProxy !== "boolean")
    ) {
      return null;
    }
    return { ...parsed, useClashProxy: parsed.useClashProxy === true } as unknown as TaskDraftCache;
  } catch {
    return null;
  }
}

/** Persists the add-task form draft to localStorage, ignoring storage failures. */
export function writeTaskDraft(draft: TaskDraftCache) {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.setItem(TASK_DRAFT_KEY, JSON.stringify(draft));
  } catch {
    // Storage may be unavailable or full; the modal still works without draft persistence.
  }
}

/** Removes the cached add-task draft from localStorage. */
export function clearTaskDraft() {
  if (typeof localStorage === "undefined") return;
  try {
    localStorage.removeItem(TASK_DRAFT_KEY);
  } catch {
    // Storage may be unavailable; nothing to clear.
  }
}
