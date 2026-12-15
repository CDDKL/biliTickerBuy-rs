import type { Settings } from "./api.ts";

/** Minimal task shape needed for proxy-exit and shared-account warnings. */
export interface TaskWarningInput {
  id: number;
  account_uid: string;
  account_name?: string;
  use_clash_proxy: boolean;
  clash_proxy_url?: string | null;
  status: string;
}

/** Advisory warnings grouped by proxy-exit overlap and shared account usage. */
export interface TaskWarnings {
  proxyExit: string[];
  sharedAccount: string[];
}

/** Default Clash listener cap used when settings do not provide one. */
export const DEFAULT_CLASH_PROXY_MAX_PORTS = 3;

/** Returns the configured proxy assignment strategy, defaulting to balanced. */
function proxyStrategy(settings: Settings): string {
  const value = settings.proxyAssignmentStrategy;
  return typeof value === "string" && value.trim() ? value.trim() : "balanced";
}

/** Returns the configured Clash listener cap clamped to 1..=64. */
export function clashMaxPorts(settings: Settings): number {
  const raw = Number(settings.clashProxyMaxPorts);
  if (!Number.isFinite(raw) || raw <= 0) return DEFAULT_CLASH_PROXY_MAX_PORTS;
  return Math.min(64, Math.max(1, Math.trunc(raw)));
}

/** Normalizes one proxy token consistently with the Rust proxy parser. */
function normalizeProxyToken(token: string): string {
  const lowered = token.trim().toLowerCase();
  if (lowered === "none" || lowered === "direct") return "none";
  return token.trim();
}

/** Builds the effective ordered proxy pool including local direct when enabled. */
export function effectiveProxyList(settings: Settings): string[] {
  const raw = typeof settings.https_proxy === "string" ? settings.https_proxy : "";
  const seen = new Set<string>();
  const list: string[] = [];
  for (const item of raw.split(/[\n,]+/)) {
    if (!item.trim()) continue;
    const normalized = normalizeProxyToken(item);
    if (normalized === "none") continue;
    const key = normalized.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    list.push(normalized);
  }
  const includeDirect = settings.proxyIncludeDirect !== false;
  if (includeDirect) list.unshift("none");
  return list;
}

/** Formats task ids into the `#1、#2` list used by Chinese warnings. */
function taskRefs(tasks: TaskWarningInput[]): string {
  return tasks.map((task) => `#${task.id}`).join("、");
}

/** Describes one account with its display name and UID when available. */
function accountLabel(uid: string, name?: string): string {
  const trimmed = name?.trim();
  if (trimmed && trimmed !== uid) return `${trimmed}（UID ${uid}）`;
  return `UID ${uid}`;
}

/** Warns when different saved tasks reuse the same account. */
function sharedAccountWarnings(tasks: TaskWarningInput[]): string[] {
  const groups = new Map<string, TaskWarningInput[]>();
  for (const task of tasks) {
    const uid = task.account_uid.trim();
    if (!uid) continue;
    const group = groups.get(uid) ?? [];
    group.push(task);
    groups.set(uid, group);
  }
  const warnings: string[] = [];
  for (const [uid, group] of groups) {
    if (group.length < 2) continue;
    const name = group.find((task) => task.account_name?.trim())?.account_name;
    warnings.push(
      `任务 ${taskRefs(group)} 使用同一账号（${accountLabel(uid, name)}），即使使用不同 IP，同一账号并发请求也可能触发风控限流；建议每个账号只保留一个任务。`,
    );
  }
  return warnings;
}

/** Warns when more Clash accounts/tasks exist than capped listener ports. */
function clashCapWarning(tasks: TaskWarningInput[], settings: Settings): string | null {
  const clashTasks = tasks.filter((task) => task.use_clash_proxy);
  if (!clashTasks.length) return null;
  const owners = new Set(clashTasks.map((task) => task.account_uid.trim() || `task:${task.id}`));
  const maxPorts = clashMaxPorts(settings);
  if (owners.size <= maxPorts) return null;
  return `Clash 独立出口最多使用 ${maxPorts} 个代理端口，当前有 ${owners.size} 个账号/任务使用 Clash 出口，超出部分会复用端口，同时启动时可能共用同一出口 IP，容易触发风控限流。`;
}

/** Builds proxy-exit warnings for the saved task list and current settings. */
export function buildTaskWarnings(tasks: TaskWarningInput[], settings: Settings): TaskWarnings {
  const proxyExit: string[] = [];
  const sharedAccount = sharedAccountWarnings(tasks);
  const effective = effectiveProxyList(settings);
  const strategy = proxyStrategy(settings);
  const clashTasks = tasks.filter((task) => task.use_clash_proxy);
  const normalTasks = tasks.filter((task) => !task.use_clash_proxy);

  if (clashTasks.length) {
    const byUrl = new Map<string, TaskWarningInput[]>();
    for (const task of clashTasks) {
      const url = (task.clash_proxy_url ?? "").trim();
      if (!url) continue;
      const group = byUrl.get(url) ?? [];
      group.push(task);
      byUrl.set(url, group);
    }
    for (const [url, group] of byUrl) {
      if (group.length < 2) continue;
      proxyExit.push(
        `任务 ${taskRefs(group)} 共用同一 Clash 代理出口（${url}），同时启动的大量请求来自同一 IP，可能触发风控限流。`,
      );
    }
    const capWarning = clashCapWarning(tasks, settings);
    if (capWarning) proxyExit.push(capWarning);
  }

  if (!effective.length || !normalTasks.length) {
    return { proxyExit, sharedAccount };
  }

  if (strategy === "local_fanout") {
    if (normalTasks.length > 1) {
      const hasDirect = effective.some((proxy) => proxy.toLowerCase() === "none");
      proxyExit.push(
        `当前为代理池并发策略，任务 ${taskRefs(normalTasks)} 会共用同一代理池${hasDirect ? "（含本地直连）" : ""}，同时启动时可能从同一出口 IP 发起大量请求，容易触发风控限流。`,
      );
    }
    return { proxyExit, sharedAccount };
  }

  if (strategy === "queue") {
    return { proxyExit, sharedAccount };
  }

  if (normalTasks.length > 1) {
    const hasDirect = effective.some((proxy) => proxy.toLowerCase() === "none");
    const detail = [
      `当前 ${effective.length} 个出口`,
      ...(hasDirect ? ["含本地直连出口（本机公网 IP）"] : []),
    ].join("，");
    proxyExit.push(
      `任务 ${taskRefs(normalTasks)} 在均匀分配/轮换策略下共用同一代理池（${detail}），同时启动时可能轮换到同一代理出口，大量请求来自同一 IP 可能触发风控限流。`,
    );
  }
  return { proxyExit, sharedAccount };
}

/** Builds contextual warnings for the task currently being added or edited. */
export function buildDraftWarnings(
  tasks: TaskWarningInput[],
  draft: TaskWarningInput,
  settings: Settings,
): TaskWarnings {
  const others = tasks.filter((task) => task.id !== draft.id);
  const uid = draft.account_uid.trim();
  const proxyExit: string[] = [];
  const sharedAccount: string[] = [];

  if (uid) {
    const sameAccount = others.filter((task) => task.account_uid.trim() === uid);
    if (sameAccount.length) {
      const name =
        draft.account_name?.trim() ||
        sameAccount.find((task) => task.account_name?.trim())?.account_name;
      sharedAccount.push(
        `当前任务与任务 ${taskRefs(sameAccount)} 使用同一账号（${accountLabel(uid, name)}），即使使用不同 IP，同一账号并发请求也可能触发风控限流；建议每个账号只保留一个任务。`,
      );
    }
  }

  const effective = effectiveProxyList(settings);
  const strategy = proxyStrategy(settings);

  if (draft.use_clash_proxy) {
    const clashOthers = others.filter((task) => task.use_clash_proxy);
    const sameAccountClash = uid
      ? clashOthers.filter((task) => task.account_uid.trim() === uid)
      : [];
    if (sameAccountClash.length) {
      const url = sameAccountClash
        .map((task) => task.clash_proxy_url?.trim())
        .find((value) => !!value);
      proxyExit.push(
        `当前任务与任务 ${taskRefs(sameAccountClash)} 使用同一账号的 Clash 固定端口${url ? `（${url}）` : ""}，同时启动时会共用同一出口 IP，大量请求可能触发风控限流。`,
      );
    } else {
      const owners = new Set(
        clashOthers.map((task) => task.account_uid.trim() || `task:${task.id}`),
      );
      owners.add(uid || `task:${draft.id}`);
      const maxPorts = clashMaxPorts(settings);
      if (owners.size > maxPorts) {
        proxyExit.push(
          `Clash 独立出口最多使用 ${maxPorts} 个代理端口，当前 Clash 账号数超过上限，新任务会复用已有端口，同时启动时可能共用同一出口 IP，容易触发风控限流。`,
        );
      }
    }
    return { proxyExit, sharedAccount };
  }

  if (!effective.length) return { proxyExit, sharedAccount };
  const normalOthers = others.filter((task) => !task.use_clash_proxy);

  if (strategy === "local_fanout") {
    if (normalOthers.length) {
      const hasDirect = effective.some((proxy) => proxy.toLowerCase() === "none");
      proxyExit.push(
        `当前为代理池并发策略，当前任务会与任务 ${taskRefs(normalOthers)} 共用同一代理池${hasDirect ? "（含本地直连）" : ""}，同时启动时可能从同一出口 IP 发起大量请求，容易触发风控限流。`,
      );
    }
    return { proxyExit, sharedAccount };
  }

  if (strategy === "queue") {
    return { proxyExit, sharedAccount };
  }

  if (normalOthers.length) {
    const hasDirect = effective.some((proxy) => proxy.toLowerCase() === "none");
    const detail = [
      `当前 ${effective.length} 个出口`,
      ...(hasDirect ? ["含本地直连出口（本机公网 IP）"] : []),
    ].join("，");
    proxyExit.push(
      `当前任务与任务 ${taskRefs(normalOthers)} 在均匀分配/轮换策略下共用同一代理池（${detail}），同时启动时可能轮换到同一代理出口，大量请求来自同一 IP 可能触发风控限流。`,
    );
  }
  return { proxyExit, sharedAccount };
}

/** Builds settings-level warnings shown on the proxy settings tab. */
export function buildProxySettingsWarnings(settings: Settings): string[] {
  const warnings: string[] = [];
  const effective = effectiveProxyList(settings);
  const strategy = proxyStrategy(settings);
  const hasDirect = effective.some((proxy) => proxy.toLowerCase() === "none");
  const hasProxy = effective.some((proxy) => proxy.toLowerCase() !== "none");

  if (hasDirect) {
    warnings.push(
      hasProxy
        ? "已启用直连（none）：同时启动的任务可能共用本地直连出口（本机公网 IP），大量请求可能触发 B 站风控限流，建议关闭直连或为任务配置独立代理。"
        : "当前未配置可用代理或已启用直连（none）：同时启动的多个任务会共用本地直连出口（本机公网 IP），大量请求可能触发 B 站风控限流，建议为不同任务配置独立代理。",
    );
  }
  if (!effective.length) {
    warnings.push("当前未配置代理且已关闭直连，任务启动会失败，请配置代理或允许直连。");
  }
  if (strategy === "balanced" && effective.length) {
    warnings.push(
      `当前为均匀分配策略：同时启动的任务会轮换使用并共用同一个代理出口池（当前 ${effective.length} 个出口${hasDirect ? "，含本地直连" : ""}），可能从同一出口 IP 发起大量请求；任务数多于出口数时会复用出口，容易触发风控限流。`,
    );
  }
  if (strategy === "local_fanout" && effective.length) {
    warnings.push(
      "当前为代理池并发策略：多个任务会共用同一个代理池，同时启动时可能从同一出口 IP 发起大量请求，容易触发风控限流。",
    );
  }
  return warnings;
}
