import {
  createRouter,
  createWebHistory,
  type RouteRecordRaw,
  type RouterHistory,
} from "vue-router";
import LogTab from "./views/LogTab.vue";
import ProblemsTab from "./views/ProblemsTab.vue";
import ProxyTab from "./views/ProxyTab.vue";
import SettingsTab from "./views/SettingsTab.vue";
import TasksTab from "./views/TasksTab.vue";
import UpdateTab from "./views/UpdateTab.vue";

/** Metadata and view component for one top-level tab. */
export const tabs = [
  { id: "tasks", path: "/tasks", label: "抢票任务", icon: "i-lucide-list-checks", comp: TasksTab },
  { id: "log", path: "/log", label: "日志", icon: "i-lucide-scroll-text", comp: LogTab },
  { id: "proxy", path: "/proxy", label: "代理设置", icon: "i-lucide-network", comp: ProxyTab },
  {
    id: "settings",
    path: "/settings",
    label: "推送设置",
    icon: "i-lucide-bell-ring",
    comp: SettingsTab,
  },
  {
    id: "update",
    path: "/update",
    label: "检查更新",
    icon: "i-lucide-refresh-cw",
    comp: UpdateTab,
  },
  {
    id: "problems",
    path: "/problems",
    label: "常见问题",
    icon: "i-lucide-circle-help",
    comp: ProblemsTab,
  },
] as const;

export type TabId = (typeof tabs)[number]["id"];

/** Route records for every tab plus root and unknown-path redirects to tasks. */
export const routes: RouteRecordRaw[] = [
  { path: "/", redirect: { name: "tasks" } },
  ...tabs.map((tab) => ({
    path: tab.path,
    name: tab.id,
    component: tab.comp,
    meta: { tab: tab.id, title: tab.label },
  })),
  { path: "/:pathMatch(.*)*", redirect: { name: "tasks" } },
];

/** Creates an app router bound to the given history implementation. */
export function createAppRouter(history: RouterHistory = createWebHistory()) {
  return createRouter({ history, routes });
}

/** Resolves an unknown route metadata value to a known tab id, defaulting to tasks. */
export function resolveTabId(value: unknown): TabId {
  return tabs.some((tab) => tab.id === value) ? (value as TabId) : "tasks";
}

export const router = createAppRouter();
