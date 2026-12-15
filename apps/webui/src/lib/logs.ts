import type { LogEvent } from "./api.ts";

export const LOG_CAP = 2000;
export const LOG_PAGE_SIZE = 200;
export const LOG_ROW_HEIGHT = 22;

/** Append SSE events in order, dropping duplicates/out-of-order replays and keeping the newest `cap`. */
export function appendEvents(list: LogEvent[], batch: LogEvent[], cap = LOG_CAP): LogEvent[] {
  let next = list;
  let cursor = list.at(-1)?.seq;
  for (const ev of batch) {
    if (cursor !== undefined && ev.seq <= cursor) continue;
    if (next === list) next = list.slice();
    next.push(ev);
    cursor = ev.seq;
  }
  if (next.length <= cap) return next;
  return next.slice(next.length - cap);
}

/** Append a single SSE event, dropping duplicates/out-of-order replays (EventSource reconnects resend). */
export function appendEvent(list: LogEvent[], ev: LogEvent, cap = LOG_CAP): LogEvent[] {
  return appendEvents(list, [ev], cap);
}

/** Prepend an older ascending page, keeping only events that precede the current oldest event. */
export function prependEvents(list: LogEvent[], older: LogEvent[]): LogEvent[] {
  const first = list[0]?.seq;
  const prefix = first === undefined ? older : older.filter((ev) => ev.seq < first);
  return prefix.length ? [...prefix, ...list] : list;
}

/** Coalesced batch handles produced by `createLogBatcher`. */
export interface LogBatcher {
  /** Buffers one event and schedules a flush when none is pending. */
  push(ev: LogEvent): void;
  /** Cancels any scheduled flush and discards buffered events. */
  cancel(): void;
}

/** Groups SSE events arriving within one short window so callers render them in a single update. */
export function createLogBatcher(onBatch: (batch: LogEvent[]) => void, delayMs = 16): LogBatcher {
  let pending: LogEvent[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** Delivers all buffered events to `onBatch` as one batch. */
  const flush = () => {
    timer = undefined;
    if (!pending.length) return;
    const batch = pending;
    pending = [];
    onBatch(batch);
  };

  return {
    /** Buffers one event and schedules a flush when none is pending. */
    push(ev: LogEvent) {
      pending.push(ev);
      if (timer === undefined) timer = setTimeout(flush, delayMs);
    },

    /** Cancels any scheduled flush and discards buffered events. */
    cancel() {
      if (timer !== undefined) clearTimeout(timer);
      timer = undefined;
      pending = [];
    },
  };
}

export function eventLevel(ev: LogEvent): "error" | "success" | "warn" | "info" {
  if (ev.kind === "task_end")
    return ev.status === "success" ? "success" : ev.status === "stopped" ? "warn" : "error";
  if (ev.kind === "payment_qr" || ev.kind === "success") return "success";
  if (ev.kind === "error" || ev.kind === "terminal") return "error";
  if (/^\[\d+\]/.test(ev.message ?? "")) return "warn";
  return "info";
}

export function formatTime(ts: number): string {
  const d = new Date(ts);
  const p = (n: number, w = 2) => String(n).padStart(w, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
}

export function formatEvent(ev: LogEvent): string {
  const who = ev.task_id == null ? "系统" : `#${ev.task_id}`;
  const text = ev.message ?? ev.countdown ?? ev.kind;
  return `${formatTime(ev.ts)} [${who}] ${text}`;
}

/** Returns whether an event passes the task and case-insensitive message text filters. */
export function matchesLogFilter(
  ev: LogEvent,
  q: { task?: number | null; text?: string },
): boolean {
  const t = q.text?.trim().toLowerCase();
  return (
    (q.task == null || ev.task_id === q.task) &&
    (!t || (ev.message ?? "").toLowerCase().includes(t))
  );
}

export function filterEvents(
  list: LogEvent[],
  q: { task?: number | null; text?: string },
): LogEvent[] {
  return list.filter((e) => matchesLogFilter(e, q));
}

/** One absolute row in the virtualized log list mapped to a loaded event. */
export interface VisibleLogRow {
  /** Absolute row index across all matching log events (0 is the oldest). */
  index: number;
  /** Loaded event rendered at that row. */
  event: LogEvent;
}

/**
 * Computes the loaded rows intersecting the viewport.
 *
 * `loaded` covers the newest suffix of `total` matching events, so the unloaded older rows occupy
 * the leading indices and are represented by empty spacer height until paged in.
 */
export function visibleLogRows(
  loaded: LogEvent[],
  total: number,
  scrollTop: number,
  viewportHeight: number,
  rowHeight = LOG_ROW_HEIGHT,
  overscan = 8,
): VisibleLogRow[] {
  if (!loaded.length || total <= 0) return [];
  const rows = Math.max(total, loaded.length);
  const unloaded = rows - loaded.length;
  const first = Math.max(0, Math.floor(scrollTop / rowHeight) - overscan);
  const last = Math.min(rows, Math.ceil((scrollTop + viewportHeight) / rowHeight) + overscan);
  const visible: VisibleLogRow[] = [];
  for (let index = first; index < last; index++) {
    const event = loaded[index - unloaded];
    if (event) visible.push({ index, event });
  }
  return visible;
}

/** Subscribe to the server's SSE log stream; returns a stop function. */
export function subscribeLogs(
  url: string,
  onEvent: (ev: LogEvent) => void,
  onState?: (s: "open" | "error") => void,
  Source: typeof EventSource | undefined = typeof EventSource === "undefined"
    ? undefined
    : EventSource,
): () => void {
  if (!Source) return () => {};
  const es = new Source(url);
  es.addEventListener("log", (m) =>
    onEvent(JSON.parse((m as MessageEvent<string>).data) as LogEvent),
  );
  es.onopen = () => onState?.("open");
  es.onerror = () => onState?.("error");
  return () => es.close();
}
