import type { LogEvent } from "./api.ts";

export const LOG_CAP = 2000;

/** Append an SSE event, dropping duplicates/out-of-order replays (EventSource reconnects resend). */
export function appendEvent(list: LogEvent[], ev: LogEvent, cap = LOG_CAP): LogEvent[] {
  const last = list.at(-1);
  if (last && ev.seq <= last.seq) return list;
  const next = [...list, ev];
  return next.length > cap ? next.slice(next.length - cap) : next;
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

export function filterEvents(
  list: LogEvent[],
  q: { task?: number | null; text?: string },
): LogEvent[] {
  const t = q.text?.trim().toLowerCase();
  return list.filter(
    (e) =>
      (q.task == null || e.task_id === q.task) &&
      (!t || (e.message ?? "").toLowerCase().includes(t)),
  );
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
