// Helpers for waiting for the local server to come back after a self-update restart.

export interface RestartWaitOptions {
  intervalMs?: number;
  timeoutMs?: number;
  sleep?: (ms: number) => Promise<void>;
  now?: () => number;
}

/** Returns true when the health version matches the target version or tag. */
export function versionMatches(version: string, targetVersion: string, tagName: string): boolean {
  const stripV = (value: string) => value.trim().replace(/^v/i, "");
  const actual = stripV(version);
  const target = stripV(targetVersion);
  const tag = stripV(tagName);
  return actual !== "" && (actual === target || actual === tag);
}

/** Polls server health until the restarted server reports the target version or times out. */
export async function waitForServerRestart(
  health: () => Promise<{ ok: boolean; version: string }>,
  targetVersion: string,
  tagName: string,
  options: RestartWaitOptions = {},
): Promise<boolean> {
  const interval = options.intervalMs ?? 800;
  const timeout = options.timeoutMs ?? 30000;
  const sleep =
    options.sleep ?? ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
  const now = options.now ?? Date.now;
  const deadline = now() + timeout;
  while (now() <= deadline) {
    try {
      const state = await health();
      if (state.ok && versionMatches(state.version, targetVersion, tagName)) {
        return true;
      }
    } catch {
      // The server is briefly unreachable while restarting; keep polling.
    }
    if (now() >= deadline) break;
    await sleep(interval);
  }
  return false;
}
