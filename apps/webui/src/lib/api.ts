// Typed client for the btb-server local API (`crates/btb-server`).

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
export interface TaskInfo {
  id: number;
  name: string;
  status: "running" | "success" | "completed" | "failed" | "stopped";
  result: { message?: string; err?: number; payment?: Payment | null } | null;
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
export type NotifySettings = Record<string, string | number>;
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

export class ApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

type Fetch = typeof fetch;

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
      req<{ status: "pending" | "confirmed" | "failed"; message?: string; name?: string }>(
        "POST",
        "/auth/qr/poll",
        { qrcode_key, timeout_ms },
      ),
    importCookies: (cookies: string) =>
      req<{ uid: string; name: string }>("POST", "/auth/cookies", { cookies }),
    setPhone: (phone: string) => req<{ phone: string }>("PUT", "/auth/phone", { phone }),
    switchAccount: (uid: string) => req<{ uid: string }>("POST", `/accounts/${enc(uid)}/switch`),
    removeAccount: (uid: string) => req<{ removed: string }>("DELETE", `/accounts/${enc(uid)}`),
    project: (input: string, date?: string) =>
      req<PurchaseContext>(
        "GET",
        `/project?input=${enc(input)}${date ? `&date=${enc(date)}` : ""}`,
      ),
    generateConfig: (s: Selection) =>
      req<{ name: string; config: Record<string, unknown>; identity: string }>(
        "POST",
        "/configs",
        s,
      ),
    configs: () => req<SavedConfig[]>("GET", "/configs"),
    deleteConfig: (name: string) => req<{ removed: string }>("DELETE", `/configs/${enc(name)}`),
    startTasks: (o: StartOptions) => req<{ task_ids: number[] }>("POST", "/tasks", o),
    tasks: () => req<TaskInfo[]>("GET", "/tasks"),
    stopTask: (id: number) => req<{ id: number }>("POST", `/tasks/${id}/stop`),
    logs: (task?: number) => req<LogEvent[]>("GET", `/logs${task ? `?task=${task}` : ""}`),
    settings: () => req<NotifySettings>("GET", "/settings"),
    saveSettings: (s: NotifySettings) => req<NotifySettings>("PUT", "/settings", s),
    notifyTest: () => req<{ name: string; ok: boolean }[]>("POST", "/notify/test"),
    update: (channel: "stable" | "prerelease") =>
      req<{ current: string; update: ReleaseInfo | null }>("GET", `/update?channel=${channel}`),
    time: () => req<{ timeoffset: number; source: string }>("GET", "/time"),
    syncTime: () => req<{ timeoffset: number; source: string }>("POST", "/time/sync"),
    errcode: (code: number) => req<{ code: number; message: string }>("GET", `/errcode/${code}`),
    logStreamUrl: (task?: number) => `${base}/api/logs/stream${task ? `?task=${task}` : ""}`,
  };
}

export type Api = ReturnType<typeof createApi>;
export const api = createApi();
