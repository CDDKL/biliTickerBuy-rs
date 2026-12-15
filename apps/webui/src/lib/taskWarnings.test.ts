import { describe, expect, it } from "vite-plus/test";
import {
  buildDraftWarnings,
  buildProxySettingsWarnings,
  buildTaskWarnings,
  clashMaxPorts,
  effectiveProxyList,
  type TaskWarningInput,
} from "./taskWarnings.ts";

/** Builds a minimal task fixture with sensible defaults for warning tests. */
function task(overrides: Partial<TaskWarningInput> & { id: number }): TaskWarningInput {
  return {
    account_uid: `acct-${overrides.id}`,
    account_name: `name-${overrides.id}`,
    use_clash_proxy: false,
    clash_proxy_url: null,
    status: "idle",
    ...overrides,
  };
}

describe("taskWarnings helpers", () => {
  it("normalizes proxy pools and keeps direct at the front when enabled", () => {
    expect(
      effectiveProxyList({
        https_proxy: "http://a:1\nsocks5://b:2,http://A:1",
        proxyIncludeDirect: true,
      }),
    ).toEqual(["none", "http://a:1", "socks5://b:2"]);
    expect(
      effectiveProxyList({ https_proxy: " http://a:1 , ", proxyIncludeDirect: false }),
    ).toEqual(["http://a:1"]);
    expect(clashMaxPorts({})).toBe(3);
    expect(clashMaxPorts({ clashProxyMaxPorts: 0 })).toBe(3);
    expect(clashMaxPorts({ clashProxyMaxPorts: 99 })).toBe(64);
  });

  it("warns about direct exits and balanced pool overlap in proxy settings", () => {
    const warnings = buildProxySettingsWarnings({
      https_proxy: "",
      proxyIncludeDirect: true,
      proxyAssignmentStrategy: "balanced",
    });
    expect(warnings.join(" ")).toContain("本地直连出口");
    expect(warnings.join(" ")).toContain("均匀分配");

    const proxyWarnings = buildProxySettingsWarnings({
      https_proxy: "http://1.1.1.1:1,http://2.2.2.2:2",
      proxyIncludeDirect: false,
      proxyAssignmentStrategy: "balanced",
    });
    expect(proxyWarnings.join(" ")).toContain("共用同一个代理出口");
    expect(proxyWarnings.join(" ")).not.toContain("本地直连");

    expect(
      buildProxySettingsWarnings({
        https_proxy: "http://1.1.1.1:1",
        proxyIncludeDirect: false,
        proxyAssignmentStrategy: "queue",
      }),
    ).toEqual([]);
  });

  it("warns when balanced assignment overlaps or tasks share local direct exit", () => {
    const direct = buildTaskWarnings([task({ id: 1 }), task({ id: 2 })], {
      https_proxy: "",
      proxyIncludeDirect: true,
      proxyAssignmentStrategy: "balanced",
    });
    expect(direct.proxyExit.join(" ")).toContain("本地直连出口");
    expect(direct.proxyExit.join(" ")).toContain("风控限流");

    const overlap = buildTaskWarnings([task({ id: 1 }), task({ id: 2 }), task({ id: 3 })], {
      https_proxy: "http://1.1.1.1:1,http://2.2.2.2:2",
      proxyIncludeDirect: false,
      proxyAssignmentStrategy: "balanced",
    });
    expect(overlap.proxyExit.join(" ")).toContain("任务 #1、#2、#3");
    expect(overlap.proxyExit.join(" ")).toContain("共用同一代理池");
    expect(overlap.proxyExit.join(" ")).toContain("当前 2 个出口");
    expect(overlap.proxyExit.join(" ")).not.toContain("本地直连");

    const distinctPool = buildTaskWarnings([task({ id: 1 }), task({ id: 2 })], {
      https_proxy: "http://1.1.1.1:1,http://2.2.2.2:2",
      proxyIncludeDirect: false,
      proxyAssignmentStrategy: "balanced",
    });
    expect(distinctPool.proxyExit.join(" ")).toContain("共用同一代理池");
    expect(distinctPool.proxyExit.join(" ")).toContain("当前 2 个出口");
  });

  it("warns when local fanout tasks share a pool containing direct", () => {
    const warnings = buildTaskWarnings([task({ id: 1 }), task({ id: 2 })], {
      https_proxy: "http://1.1.1.1:1",
      proxyIncludeDirect: true,
      proxyAssignmentStrategy: "local_fanout",
    });
    expect(warnings.proxyExit.join(" ")).toContain("代理池并发");
    expect(warnings.proxyExit.join(" ")).toContain("本地直连");
  });

  it("warns when different tasks reuse one account", () => {
    const warnings = buildTaskWarnings(
      [
        task({ id: 1, account_uid: "10001", account_name: "alpha" }),
        task({ id: 2, account_uid: "10001", account_name: "alpha" }),
      ],
      {
        https_proxy: "http://1.1.1.1:1,http://2.2.2.2:2",
        proxyIncludeDirect: false,
        proxyAssignmentStrategy: "balanced",
      },
    );
    expect(warnings.sharedAccount.join(" ")).toContain("任务 #1、#2");
    expect(warnings.sharedAccount.join(" ")).toContain("同一账号");
    expect(warnings.sharedAccount.join(" ")).toContain("即使使用不同 IP");
    expect(warnings.sharedAccount.join(" ")).toContain("alpha（UID 10001）");
  });

  it("warns when Clash tasks share a listener or exceed the port cap", () => {
    const shared = buildTaskWarnings(
      [
        task({
          id: 1,
          use_clash_proxy: true,
          clash_proxy_url: "http://127.0.0.1:1001",
        }),
        task({
          id: 2,
          use_clash_proxy: true,
          clash_proxy_url: "http://127.0.0.1:1001",
        }),
      ],
      { clashProxyMaxPorts: 3 },
    );
    expect(shared.proxyExit.join(" ")).toContain("同一 Clash 代理出口");
    expect(shared.proxyExit.join(" ")).toContain("http://127.0.0.1:1001");

    const capped = buildTaskWarnings(
      [
        task({
          id: 1,
          account_uid: "1",
          use_clash_proxy: true,
          clash_proxy_url: "http://127.0.0.1:1001",
        }),
        task({
          id: 2,
          account_uid: "2",
          use_clash_proxy: true,
          clash_proxy_url: "http://127.0.0.1:1002",
        }),
        task({
          id: 3,
          account_uid: "3",
          use_clash_proxy: true,
          clash_proxy_url: "http://127.0.0.1:1003",
        }),
      ],
      { clashProxyMaxPorts: 2 },
    );
    expect(capped.proxyExit.join(" ")).toContain("最多使用 2 个代理端口");
    expect(capped.proxyExit.join(" ")).toContain("复用端口");
  });

  it("builds contextual draft warnings without flagging the edited task itself", () => {
    const existing = [
      task({ id: 1, account_uid: "10001", account_name: "alpha" }),
      task({
        id: 2,
        account_uid: "10002",
        account_name: "beta",
        use_clash_proxy: true,
        clash_proxy_url: "http://127.0.0.1:1002",
      }),
    ];
    const directDraft = buildDraftWarnings(
      existing,
      task({ id: -1, account_uid: "10001", account_name: "alpha" }),
      {
        https_proxy: "",
        proxyIncludeDirect: true,
        proxyAssignmentStrategy: "balanced",
      },
    );
    expect(directDraft.sharedAccount.join(" ")).toContain("当前任务与任务 #1");
    expect(directDraft.proxyExit.join(" ")).toContain("本地直连出口");
    expect(directDraft.proxyExit.join(" ")).toContain("任务 #1");

    const selfEdit = buildDraftWarnings(
      existing,
      task({
        id: 2,
        account_uid: "10002",
        account_name: "beta",
        use_clash_proxy: true,
        clash_proxy_url: "http://127.0.0.1:1002",
      }),
      { clashProxyMaxPorts: 3 },
    );
    expect(selfEdit.sharedAccount).toEqual([]);
    expect(selfEdit.proxyExit).toEqual([]);

    const sameAccountClash = buildDraftWarnings(
      [
        task({
          id: 2,
          account_uid: "10002",
          account_name: "beta",
          use_clash_proxy: true,
          clash_proxy_url: "http://127.0.0.1:1002",
        }),
      ],
      task({ id: -1, account_uid: "10002", account_name: "beta", use_clash_proxy: true }),
      { clashProxyMaxPorts: 3 },
    );
    expect(sameAccountClash.proxyExit.join(" ")).toContain("Clash 固定端口");
    expect(sameAccountClash.proxyExit.join(" ")).toContain("http://127.0.0.1:1002");

    const cappedDraft = buildDraftWarnings(
      [
        task({
          id: 1,
          account_uid: "A",
          use_clash_proxy: true,
          clash_proxy_url: "http://127.0.0.1:1001",
        }),
        task({
          id: 2,
          account_uid: "B",
          use_clash_proxy: true,
          clash_proxy_url: "http://127.0.0.1:1002",
        }),
      ],
      task({ id: -1, account_uid: "C", use_clash_proxy: true }),
      { clashProxyMaxPorts: 2 },
    );
    expect(cappedDraft.proxyExit.join(" ")).toContain("最多使用 2 个代理端口");
  });
});
