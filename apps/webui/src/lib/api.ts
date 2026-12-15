// Typed client for the btb-server local API (`apps/server`).

export interface AccountSummary {
  uid: string;
  name: string;
  face: string;
  level: number;
  is_vip: boolean;
}
export interface AuthState {
  logged_in: boolean;
  uid: string | null;
  name: string | null;
  level: number | null;
  accounts: AccountSummary[];
  phone: string;
}
export interface TicketOption {
  id: number;
  price: number;
  desc: string;
  display: string;
  screen: string;
  screen_id: number;
  project_id: number;
  sale_status: string;
  sale_start?: string;
  link_id?: number;
}
export interface Buyer {
  id?: number;
  name: string;
  id_type?: number;
  personal_id?: string;
}
export interface Address {
  id: number;
  name: string;
  phone: string;
  prov: string;
  city: string;
  area: string;
  addr: string;
}
export interface PurchaseContext {
  project_id: number;
  project_name: string;
  project_url: string;
  username: string;
  phone: string;
  is_hot_project: boolean;
  sales_dates: string[];
  selected_date: string | null;
  ticket_options: TicketOption[];
  buyers: Buyer[];
  addresses: Address[];
}
export interface Selection {
  project_id: number;
  ticket_index: number;
  buyer_indices: number[];
  address_index: number;
  buyer: string;
  tel: string;
}
export interface SavedConfig {
  name: string;
  detail: string | null;
  sale_start: string | null;
  username: string | null;
  identity: string;
}
export interface Payment {
  order_id?: unknown;
  payment_url?: string | null;
  payment_code_url?: string | null;
}
export type TaskStatus =
  | "idle"
  | "queued"
  | "running"
  | "success"
  | "completed"
  | "failed"
  | "stopped";
export interface TaskInfo {
  id: number;
  name: string;
  account_uid: string;
  account_name: string;
  project_input: string;
  date: string | null;
  project_id: number;
  project_url: string;
  project_name: string;
  ticket_display: string;
  sale_start: string;
  ticket_index: number;
  buyer_indices: number[];
  address_index: number;
  buyer: string;
  tel: string;
  time_start: string;
  interval_ms: number;
  retry_limit: number;
  max_rounds: number | null;
  notify: boolean;
  prearm: boolean;
  use_clash_proxy: boolean;
  clash_proxy_url?: string | null;
  created_at: number;
  updated_at: number;
  status: TaskStatus;
  result: { message?: string; err?: number; payment?: Payment | null } | null;
}
export interface TaskDraft {
  account_uid: string;
  project_input: string;
  date?: string;
  project_id: number;
  ticket_index: number;
  buyer_indices: number[];
  address_index: number;
  buyer: string;
  tel: string;
  time_start: string;
  interval_ms: number;
  retry_limit: number;
  max_rounds?: number;
  notify: boolean;
  prearm: boolean;
  use_clash_proxy: boolean;
}
export interface StartOptions {
  configs: string[];
  time_start: string;
  interval_ms: number;
  retry_limit?: number;
  max_rounds?: number;
  notify: boolean;
  prearm: boolean;
}
export interface LogEvent {
  seq: number;
  task_id: number | null;
  ts: number;
  kind: string;
  message?: string | null;
  status?: string;
  countdown?: string;
  payment?: Payment;
  stage?: string;
  elapsed_ms?: number;
  attempt_current?: number;
  attempt_total?: number;
}
export interface LogQuery {
  task?: number;
  text?: string;
  before?: number;
  after?: number;
  limit?: number;
}
export interface LogPage {
  events: LogEvent[];
  total: number;
  limit: number;
  has_more: boolean;
  capacity: number;
  latest_seq: number;
  task_ids: number[];
}
export type SettingValue = string | number | boolean;
export type Settings = Record<string, SettingValue>;
export type NotifySettings = Settings;
export interface ProxyTestResult {
  proxy: string;
  status: "success" | "partial" | "failed";
  response_time: number | null;
  error: string | null;
  ip_info: string | null;
}
export interface ProxyTestResponse {
  results: ProxyTestResult[];
  output: string;
  result?: string;
  text?: string;
}
export interface ProxyFetchResponse {
  proxies: string[];
  count: number;
  proxy_string: string;
  text: string;
  masked_api_url: string;
  message: string;
  result?: string;
}
export interface ReleaseInfo {
  version: string;
  tag_name: string;
  name: string;
  html_url: string;
  body: string;
  prerelease: boolean;
  published_at: string;
  assets: { name: string; browser_download_url: string; size: number }[];
}
export interface ApplyUpdateResult {
  ok: boolean;
  current: string;
  version: string;
  tag_name: string;
  replaced: string[];
  restarting: boolean;
  message: string;
}

export class ApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

type Fetch = typeof fetch;

/** Builds a leading-`?` query string from defined non-empty parameters. */
function toQuery(params: Record<string, string | number | undefined>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === "") continue;
    search.set(key, String(value));
  }
  const qs = search.toString();
  return qs ? `?${qs}` : "";
}

export function createApi(base = "", fetchImpl: Fetch = (...a) => fetch(...a)) {
  async function req<T>(method: string, path: string, body?: unknown): Promise<T> {
    const r = await fetchImpl(`${base}/api${path}`, {
      method,
      headers: body === undefined ? undefined : { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await r.text();
    const data: unknown = text ? JSON.parse(text) : null;
    if (!r.ok) {
      const msg = (data as { error?: string } | null)?.error ?? `HTTP ${r.status}`;
      throw new ApiError(r.status, msg);
    }
    return data as T;
  }
  const enc = encodeURIComponent;
  return {
    health: () => req<{ ok: boolean; version: string }>("GET", "/health"),
    authState: () => req<AuthState>("GET", "/auth/state"),
    qrStart: () => req<{ login_url: string; qrcode_key: string }>("POST", "/auth/qr"),
    qrPoll: (qrcode_key: string, timeout_ms = 2000) =>
      req<{
        status: "pending" | "confirmed" | "failed";
        message?: string;
        name?: string;
        uid?: string;
      }>("POST", "/auth/qr/poll", { qrcode_key, timeout_ms }),
    importCookies: (cookies: string) =>
      req<{ uid: string; name: string }>("POST", "/auth/cookies", { cookies }),
    setPhone: (phone: string) => req<{ phone: string }>("PUT", "/auth/phone", { phone }),
    removeAccount: (uid: string) => req<{ removed: string }>("DELETE", `/accounts/${enc(uid)}`),
    project: (input: string, date?: string, uid?: string) =>
      req<PurchaseContext>(
        "GET",
        `/project?input=${enc(input)}${date ? `&date=${enc(date)}` : ""}${uid ? `&uid=${enc(uid)}` : ""}`,
      ),
    generateConfig: (s: Selection) =>
      req<{ name: string; config: Record<string, unknown>; identity: string }>(
        "POST",
        "/configs",
        s,
      ),
    configs: () => req<SavedConfig[]>("GET", "/configs"),
    deleteConfig: (name: string) => req<{ removed: string }>("DELETE", `/configs/${enc(name)}`),
    createTask: (draft: TaskDraft) =>
      req<{ task_ids: number[]; task: TaskInfo }>("POST", "/tasks", draft),
    startTasks: (o: StartOptions) => req<{ task_ids: number[] }>("POST", "/tasks", o),
    tasks: () => req<TaskInfo[]>("GET", "/tasks"),
    updateTask: (id: number, draft: TaskDraft) => req<TaskInfo>("PUT", `/tasks/${id}`, draft),
    startTask: (id: number) => req<TaskInfo>("POST", `/tasks/${id}/start`),
    deleteTask: (id: number) => req<{ removed: number }>("DELETE", `/tasks/${id}`),
    taskConfig: (id: number) => req<Record<string, unknown>>("GET", `/tasks/${id}/config`),
    stopTask: (id: number) => req<{ id: number }>("POST", `/tasks/${id}/stop`),
    logs: (q: LogQuery = {}) =>
      req<LogPage>(
        "GET",
        `/logs${toQuery({
          task: q.task,
          text: q.text?.trim(),
          before: q.before,
          after: q.after,
          limit: q.limit,
        })}`,
      ),
    settings: () => req<Settings>("GET", "/settings"),
    saveSettings: (s: Settings) => req<Settings>("PUT", "/settings", s),
    notifyTest: () => req<{ name: string; ok: boolean }[]>("POST", "/notify/test"),
    proxyTest: (proxies: string, timeout = 10) =>
      req<ProxyTestResponse>("POST", "/proxy/test", { proxies, timeout }),
    proxyFetch: (api_url: string, protocol: string, count?: number) =>
      req<ProxyFetchResponse>("POST", "/proxy/fetch", { api_url, protocol, count }),
    update: (channel: "stable" | "prerelease") =>
      req<{ current: string; update: ReleaseInfo | null }>("GET", `/update?channel=${channel}`),
    applyUpdate: (channel: "stable" | "prerelease") =>
      req<ApplyUpdateResult>("POST", "/update/apply", { channel }),
    time: () => req<{ timeoffset: number; source: string }>("GET", "/time"),
    syncTime: () => req<{ timeoffset: number; source: string }>("POST", "/time/sync"),
    errcode: (code: number) => req<{ code: number; message: string }>("GET", `/errcode/${code}`),
    logStreamUrl: (task?: number, after?: number) =>
      `${base}/api/logs/stream${toQuery({ task, after })}`,
  };
}

export type Api = ReturnType<typeof createApi>;
export const api = createApi();
