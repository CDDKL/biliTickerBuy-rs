import { describe, expect, it, vi } from "vite-plus/test";
import type { LogEvent } from "./api.ts";
import {
  appendEvent,
  appendEvents,
  createLogBatcher,
  eventLevel,
  filterEvents,
  formatEvent,
  LOG_ROW_HEIGHT,
  prependEvents,
  subscribeLogs,
  visibleLogRows,
} from "./logs.ts";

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
  it("appends a batch with one copy, dropping replays and capping once", () => {
    const initial = [ev(1), ev(2)];
    const batch = [ev(2), ev(3), ev(2), ev(4), ev(5)];
    const next = appendEvents(initial, batch, 4);
    expect(next.map((e) => e.seq)).toEqual([2, 3, 4, 5]);
    expect(initial.map((e) => e.seq)).toEqual([1, 2]);
    expect(appendEvents(initial, [ev(1)])).toBe(initial);
  });
  it("prepends only older events from an earlier page", () => {
    const l = [ev(4), ev(5)];
    expect(prependEvents(l, [ev(1), ev(2), ev(3), ev(4)]).map((e) => e.seq)).toEqual([
      1, 2, 3, 4, 5,
    ]);
    expect(prependEvents(l, [ev(5), ev(6)])).toBe(l);
  });
  it("coalesces pushed events into one batched callback", () => {
    vi.useFakeTimers();
    try {
      const batches: number[][] = [];
      const batcher = createLogBatcher((batch) => batches.push(batch.map((e) => e.seq)));
      batcher.push(ev(1));
      batcher.push(ev(2));
      batcher.push(ev(3));
      expect(batches).toEqual([]);
      vi.advanceTimersByTime(16);
      expect(batches).toEqual([[1, 2, 3]]);
      batcher.push(ev(4));
      batcher.cancel();
      vi.advanceTimersByTime(16);
      expect(batches).toEqual([[1, 2, 3]]);
    } finally {
      vi.useRealTimers();
    }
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

describe("virtual rows", () => {
  it("maps the newest loaded suffix to absolute total rows", () => {
    const loaded = [ev(99), ev(100)];
    const rows = visibleLogRows(
      loaded,
      100,
      98 * LOG_ROW_HEIGHT,
      LOG_ROW_HEIGHT * 4,
      LOG_ROW_HEIGHT,
      0,
    );
    expect(rows.map((r) => [r.index, r.event.seq])).toEqual([
      [98, 99],
      [99, 100],
    ]);
    expect(visibleLogRows(loaded, 100, 0, LOG_ROW_HEIGHT * 4, LOG_ROW_HEIGHT, 0)).toEqual([]);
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
