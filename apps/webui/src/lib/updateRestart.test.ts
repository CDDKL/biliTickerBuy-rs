import { describe, expect, it, vi } from "vite-plus/test";
import { versionMatches, waitForServerRestart } from "./updateRestart.ts";

describe("updateRestart", () => {
  it("matches package versions against target version and tag", () => {
    expect(versionMatches("0.3.0", "0.3.0", "v0.3.0")).toBe(true);
    expect(versionMatches("v0.3.0", "0.3.0", "v0.3.0")).toBe(true);
    expect(versionMatches("0.2.0", "0.3.0", "v0.3.0")).toBe(false);
    expect(versionMatches("", "0.3.0", "v0.3.0")).toBe(false);
  });

  it("retries through restart downtime and resolves on the new version", async () => {
    let time = 0;
    const health = vi
      .fn()
      .mockRejectedValueOnce(new Error("connection refused"))
      .mockResolvedValueOnce({ ok: true, version: "0.2.0" })
      .mockResolvedValue({ ok: true, version: "0.3.0" });
    const ok = await waitForServerRestart(health, "0.3.0", "v0.3.0", {
      intervalMs: 500,
      timeoutMs: 2000,
      now: () => time,
      sleep: async (ms) => {
        time += ms;
      },
    });
    expect(ok).toBe(true);
    expect(health).toHaveBeenCalledTimes(3);
  });

  it("returns false after the timeout when the new version never appears", async () => {
    let time = 0;
    const health = vi.fn().mockResolvedValue({ ok: true, version: "0.2.0" });
    const ok = await waitForServerRestart(health, "0.3.0", "v0.3.0", {
      intervalMs: 400,
      timeoutMs: 1000,
      now: () => time,
      sleep: async (ms) => {
        time += ms;
      },
    });
    expect(ok).toBe(false);
    expect(health).toHaveBeenCalledTimes(3);
  });
});
