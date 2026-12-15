import { useToast } from "@nuxt/ui/composables/useToast";
import { onScopeDispose, reactive, ref } from "vue";

/** Duration in milliseconds for success button states and floating toasts. */
export const ACTION_FEEDBACK_MS = 3000;

export type ActionStatus = "idle" | "loading" | "success";

/** Converts an unknown thrown value into a human-readable error message. */
export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Composable exposing short-lived success/error toasts anchored at the top of the viewport. */
export function useNotify() {
  const toast = useToast();

  /** Shows a success toast that disappears after a few seconds. */
  function success(title: string, description?: string) {
    toast.add({
      title,
      description,
      color: "success",
      icon: "i-lucide-circle-check",
      duration: ACTION_FEEDBACK_MS,
    });
  }

  /** Shows an error toast from a thrown error or message, optionally with a custom title. */
  function error(err: unknown, title?: string) {
    const message = errorMessage(err);
    toast.add({
      title: title ?? message,
      description: title ? message : undefined,
      color: "error",
      icon: "i-lucide-circle-alert",
      duration: ACTION_FEEDBACK_MS,
    });
  }

  return { success, error };
}

export interface ActionController {
  /** Current action phase. */
  readonly status: ActionStatus;
  /** Whether the action is currently running. */
  readonly loading: boolean;
  /** Whether the action just completed successfully. */
  readonly success: boolean;
  /** Clears any pending timer and returns the action to idle. */
  reset(): void;
  /** Runs an async action, resetting on failure and auto-clearing success after a delay. */
  run<T>(fn: () => Promise<T>): Promise<T | undefined>;
}

/** Tracks loading/success state for one async button action and shows error toasts on failure. */
export function useAction(
  options: { resetMs?: number; onError?: (error: unknown) => void } = {},
): ActionController {
  const { resetMs = ACTION_FEEDBACK_MS, onError } = options;
  const notify = useNotify();
  const status = ref<ActionStatus>("idle");
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** Cancels any pending success-reset timer. */
  function clearTimer() {
    if (timer === undefined) return;
    clearTimeout(timer);
    timer = undefined;
  }

  onScopeDispose(clearTimer);

  /** Cancels any pending reset timer and returns the action to idle. */
  function reset() {
    clearTimer();
    status.value = "idle";
  }

  /** Runs the async action and updates its visible phase. */
  async function run<T>(fn: () => Promise<T>): Promise<T | undefined> {
    clearTimer();
    status.value = "loading";
    try {
      const result = await fn();
      status.value = "success";
      timer = setTimeout(() => {
        status.value = "idle";
        timer = undefined;
      }, resetMs);
      return result;
    } catch (e) {
      status.value = "idle";
      if (onError) onError(e);
      else notify.error(e);
      return undefined;
    }
  }

  return {
    get status() {
      return status.value;
    },
    get loading() {
      return status.value === "loading";
    },
    get success() {
      return status.value === "success";
    },
    reset,
    run,
  };
}

export interface ActionMap {
  /** Returns the current phase for a keyed action. */
  statusOf(key: string | number): ActionStatus;
  /** Runs an async action for a key, updating loading/success state and toasting errors. */
  run<T>(key: string | number, fn: () => Promise<T>): Promise<T | undefined>;
}

/** Tracks loading/success state for multiple keyed async actions (for example per task card). */
export function useActionMap(
  options: { resetMs?: number; onError?: (error: unknown) => void } = {},
): ActionMap {
  const { resetMs = ACTION_FEEDBACK_MS, onError } = options;
  const notify = useNotify();
  const states = reactive<Record<string, ActionStatus>>({});
  const timers = new Map<string, ReturnType<typeof setTimeout>>();

  /** Cancels any pending reset timer for a key. */
  function clearTimer(key: string) {
    const timer = timers.get(key);
    if (timer === undefined) return;
    clearTimeout(timer);
    timers.delete(key);
  }

  /** Returns the phase for a key, defaulting to idle. */
  function statusOf(key: string | number): ActionStatus {
    return states[String(key)] ?? "idle";
  }

  /** Stops all outstanding reset timers when the owning component unmounts. */
  function disposeAll() {
    for (const timer of timers.values()) clearTimeout(timer);
    timers.clear();
  }

  onScopeDispose(disposeAll);

  /** Runs an async action for a key and updates its visible phase. */
  async function run<T>(key: string | number, fn: () => Promise<T>): Promise<T | undefined> {
    const id = String(key);
    clearTimer(id);
    states[id] = "loading";
    try {
      const result = await fn();
      states[id] = "success";
      timers.set(
        id,
        setTimeout(() => {
          states[id] = "idle";
          timers.delete(id);
        }, resetMs),
      );
      return result;
    } catch (e) {
      states[id] = "idle";
      if (onError) onError(e);
      else notify.error(e);
      return undefined;
    }
  }

  return { statusOf, run };
}
