import { describe, expect, it, vi } from "vite-plus/test";
import type { LogEvent } from "./api.ts";
import { appendEvent, eventLevel, filterEvents, formatEvent, subscribeLogs } from "./logs.ts";

const ev = (seq: number, extra: Partial<LogEvent> = {}): LogEvent => ({
  seq,
  task_id: 1,
  ts: 0,
  kind: "log",
  message: `m${seq}`,
  ...extra,
});

describe("appendEvent", () => {
  it("appends in order and ignores replayed seqs", () => {
    let l = appendEvent([], ev(1));
    l = appendEvent(l, ev(2));
    expect(appendEvent(l, ev(2))).toBe(l);
    expect(appendEvent(l, ev(1))).toBe(l);
    expect(l.map((e) => e.seq)).toEqual([1, 2]);
  });
  it("caps the buffer, keeping the newest", () => {
    let l: LogEvent[] = [];
    for (let i = 1; i <= 5; i++) l = appendEvent(l, ev(i), 3);
    expect(l.map((e) => e.seq)).toEqual([3, 4, 5]);
  });
});

describe("levels and formatting", () => {
  it("classifies events", () => {
    expect(eventLevel(ev(1, { kind: "task_end", status: "success" }))).toBe("success");
    expect(eventLevel(ev(1, { kind: "task_end", status: "failed" }))).toBe("error");
    expect(eventLevel(ev(1, { kind: "task_end", status: "stopped" }))).toBe("warn");
    expect(eventLevel(ev(1, { message: "[100009] 库存不足" }))).toBe("warn");
    expect(eventLevel(ev(1, { kind: "payment_qr" }))).toBe("success");
    expect(eventLevel(ev(1))).toBe("info");
  });
  it("formats with task and system labels", () => {
    const ts = new Date(2026, 0, 2, 3, 4, 5, 6).getTime();
    expect(formatEvent(ev(1, { ts }))).toBe("03:04:05.006 [#1] m1");
    expect(formatEvent(ev(1, { ts, task_id: null, message: null, countdown: "00:10" }))).toBe(
      "03:04:05.006 [系统] 00:10",
    );
  });
  it("filters by task and text", () => {
    const l = [ev(1), ev(2, { task_id: 2, message: "库存不足" }), ev(3, { task_id: null })];
    expect(filterEvents(l, { task: 2 }).map((e) => e.seq)).toEqual([2]);
    expect(filterEvents(l, { text: "库存" }).map((e) => e.seq)).toEqual([2]);
    expect(filterEvents(l, {})).toHaveLength(3);
  });
});

describe("subscribeLogs", () => {
  it("parses `log` events and reports connection state", () => {
    const handlers: Record<string, (m: MessageEvent) => void> = {};
    const close = vi.fn();
    class FakeSource {
      onopen: (() => void) | null = null;
      onerror: (() => void) | null = null;
      static last: FakeSource;
      url: string;
      constructor(url: string) {
        this.url = url;
        FakeSource.last = this;
      }
      addEventListener(t: string, h: (m: MessageEvent) => void) {
        handlers[t] = h;
      }
      close = close;
    }
    const got: LogEvent[] = [];
    const states: string[] = [];
    const stop = subscribeLogs(
      "/api/logs/stream",
      (e) => got.push(e),
      (s) => states.push(s),
      FakeSource as unknown as typeof EventSource,
    );
    expect(FakeSource.last.url).toBe("/api/logs/stream");
    FakeSource.last.onopen?.();
    handlers.log!(new MessageEvent("log", { data: JSON.stringify(ev(7)) }));
    FakeSource.last.onerror?.();
    expect(got[0]!.seq).toBe(7);
    expect(states).toEqual(["open", "error"]);
    stop();
    expect(close).toHaveBeenCalled();
  });
});
