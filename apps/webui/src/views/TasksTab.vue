<script setup lang="ts">
import UAlert from "@nuxt/ui/components/Alert.vue";
import UBadge from "@nuxt/ui/components/Badge.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UDropdownMenu from "@nuxt/ui/components/DropdownMenu.vue";
import type { DropdownMenuItem } from "@nuxt/ui/components/DropdownMenu.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import USeparator from "@nuxt/ui/components/Separator.vue";
import { useIntervalFn } from "@vueuse/core";
import { computed, onMounted, ref, watch } from "vue";
import HistoryInput from "../components/HistoryInput.vue";
import { api, type AuthState, type Settings, type TaskInfo } from "../lib/api.ts";
import { useAction, useActionMap, useNotify } from "../lib/feedback.ts";
import { STATUS_TEXT, maskPhone } from "../lib/format.ts";
import { useHistory } from "../lib/history.ts";
import { buildTaskWarnings } from "../lib/taskWarnings.ts";
import AccountListDialog from "./AccountListDialog.vue";
import AddAccountDialog from "./AddAccountDialog.vue";
import QrImage from "./QrImage.vue";
import TaskLogDialog from "./TaskLogDialog.vue";
import TaskModal from "./TaskModal.vue";

const auth = ref<AuthState | null>(null);
const tasks = ref<TaskInfo[]>([]);
const settings = ref<Settings>({});
const time = ref<{ timeoffset: number; source: string } | null>(null);
const notify = useNotify();
const refreshAction = useAction();
const phoneAction = useAction();
const syncTimeAction = useAction();
const cardActions = useActionMap();
const accountActions = useActionMap();

/** Computes advisory warnings for shared proxy exits and repeated accounts. */
const taskWarnings = computed(() => buildTaskWarnings(tasks.value, settings.value));

const phoneHistory = useHistory("contact-phone");
const phone = ref(phoneHistory.latest.value);
const savedPhone = ref("");
const baselinePhone = ref(phoneHistory.latest.value.trim());
const phoneSaved = computed(() => savedPhone.value !== "" && phone.value === savedPhone.value);
const phoneDirty = computed(() => phone.value.trim() !== baselinePhone.value);
const phoneDisplay = computed(() => (phoneSaved.value ? maskPhone(phone.value) : phone.value));

watch(phone, (value) => {
  if (!phoneAction.success || value.trim() === baselinePhone.value) return;
  phoneAction.reset();
});

const editor = ref<{ key: number; mode: "add" | "edit"; task?: TaskInfo } | null>(null);
const logTask = ref<TaskInfo | null>(null);
const accountsOpen = ref(false);
const addAccountOpen = ref(false);

const STATUS_COLOR: Record<string, "success" | "info" | "warning" | "error" | "neutral"> = {
  idle: "warning",
  queued: "info",
  running: "info",
  success: "success",
  completed: "success",
  failed: "error",
  stopped: "warning",
};

/** Applies a backend auth state response to the local auth and phone fields. */
function applyAuth(next: AuthState) {
  auth.value = next;
  if (next.phone) {
    phone.value = next.phone;
    savedPhone.value = next.phone;
    baselinePhone.value = next.phone.trim();
    phoneAction.reset();
    phoneHistory.add(next.phone);
    return;
  }
  if (!phone.value) {
    phone.value = phoneHistory.latest.value;
    baselinePhone.value = phone.value.trim();
  }
}

/** Fetches the latest auth state and stores it locally. */
async function fetchAuth(): Promise<AuthState> {
  const next = await api.authState();
  applyAuth(next);
  return next;
}

/** Refreshes the logged-in state, account list and stored phone number. */
function refreshAuth() {
  return fetchAuth().catch((e) => notify.error(e));
}

/** Loads the task list, proxy settings and clock status from the server. */
async function loadDashboard() {
  const [nextTasks, nextTime, nextSettings] = await Promise.all([
    api.tasks(),
    api.time(),
    api.settings().catch(() => ({})),
  ]);
  tasks.value = nextTasks;
  time.value = nextTime;
  settings.value =
    nextSettings && typeof nextSettings === "object" ? (nextSettings as Settings) : {};
}

/** Refreshes the dashboard for the manual refresh button and shows success feedback. */
const refreshList = () =>
  refreshAction.run(async () => {
    await loadDashboard();
    notify.success("列表已刷新");
  });

/** Shows a success toast emitted by the add-account dialog. */
function onAccountNotice(message: string) {
  notify.success(message);
}

/** Saves the contact phone number used for risk verification and remembers it in history. */
const savePhone = () =>
  phoneAction.run(async () => {
    const value = phone.value.trim();
    await api.setPhone(value);
    phoneHistory.add(value);
    if (phone.value === value) {
      savedPhone.value = value;
      baselinePhone.value = value;
    }
    notify.success("手机号已保存");
  });

/** Removes a saved account from the account list (no active-account switching). */
const removeAccount = (uid: string) =>
  accountActions.run(`remove:${uid}`, async () => {
    await api.removeAccount(uid);
    await fetchAuth();
    notify.success("账号已移除");
  });

/** Returns the removal phase for one account row. */
const accountActionStatus = (uid: string) => accountActions.statusOf(`remove:${uid}`);

/** Syncs the local clock offset with the configured time service. */
const syncTime = () =>
  syncTimeAction.run(async () => {
    time.value = await api.syncTime();
    notify.success("时间已同步");
  });

/** Default account used when adding a new task. */
const defaultUid = computed(
  () =>
    auth.value?.accounts.find((a) => a.uid === auth.value?.uid)?.uid ??
    auth.value?.accounts[0]?.uid ??
    null,
);

/** Opens the empty add-task dialog. */
function openAdd() {
  editor.value = { key: Date.now(), mode: "add" };
}

/** Opens the task dialog prefilled for editing; active tasks are editable and restart on save-and-run. */
function openEdit(task: TaskInfo) {
  editor.value = { key: Date.now(), mode: "edit", task };
}

/** Reloads dashboard data after a change and shows a success toast when it completes. */
async function refreshAfterChange(message: string) {
  try {
    await loadDashboard();
    notify.success(message);
  } catch (e) {
    notify.error(e);
  }
}

/** Applies a saved task from the add/edit dialog and refreshes the list. */
const onSaved = (task: TaskInfo, ran = false) => {
  const wasEdit = editor.value?.mode === "edit";
  editor.value = null;
  const message = wasEdit
    ? ran
      ? "任务已更新并开始运行"
      : "任务已更新"
    : `任务已添加：${task.project_name || task.name}`;
  void refreshAfterChange(message);
};

/** Returns whether a task is still queued or running. */
function isActive(task: TaskInfo): boolean {
  return task.status === "running" || task.status === "queued";
}

/** Opens the per-task live log dialog. */
function openLogs(task: TaskInfo) {
  logTask.value = task;
}

/** Builds the per-card dropdown menu items for secondary task actions. */
function taskMenuItems(task: TaskInfo): DropdownMenuItem[] {
  return [
    {
      label: "导出配置",
      icon: "i-lucide-download",
      testId: "export-task",
      onSelect: () => exportConfig(task),
    },
    { type: "separator" },
    {
      label: "删除任务",
      icon: "i-lucide-trash-2",
      color: "error",
      testId: "delete-task",
      onSelect: () => removeTask(task),
    },
  ];
}

/** Returns the current button-action phase for a task card action. */
const taskActionStatus = (action: string, id: number) => cardActions.statusOf(`${action}:${id}`);

/** Starts a stopped/idle task again using its stored configuration. */
const startTask = (task: TaskInfo) =>
  cardActions.run(`start:${task.id}`, async () => {
    await api.startTask(task.id);
    tasks.value = await api.tasks();
    notify.success(`任务 #${task.id} 已开始`);
  });

/** Requests the server to stop a running task. */
const stopTask = (task: TaskInfo) =>
  cardActions.run(`stop:${task.id}`, async () => {
    await api.stopTask(task.id);
    tasks.value = await api.tasks();
    notify.success(`已发送停止请求：任务 #${task.id}`);
  });

/** Deletes a task, stopping it first and removing its saved config. */
const removeTask = (task: TaskInfo) =>
  cardActions.run(`delete:${task.id}`, async () => {
    await api.deleteTask(task.id);
    if (logTask.value?.id === task.id) logTask.value = null;
    tasks.value = await api.tasks();
    notify.success(`任务已删除：#${task.id}`);
  });

/** Downloads the task's full saved config JSON through the browser. */
const exportConfig = (task: TaskInfo) =>
  cardActions.run(`export:${task.id}`, async () => {
    const cfg = await api.taskConfig(task.id);
    const text = JSON.stringify(cfg, null, 2);
    const blob = new Blob([text], { type: "application/json" });
    const url =
      typeof URL.createObjectURL === "function"
        ? URL.createObjectURL(blob)
        : `data:application/json;charset=utf-8,${encodeURIComponent(text)}`;
    const link = document.createElement("a");
    link.href = url;
    link.download = task.name || `task-${task.id}.json`;
    document.body.appendChild(link);
    link.click();
    link.remove();
    if (url.startsWith("blob:") && typeof URL.revokeObjectURL === "function") {
      URL.revokeObjectURL(url);
    }
    notify.success(`已导出配置：${link.download}`);
  });

const anyActive = computed(() => tasks.value.some(isActive));
useIntervalFn(async () => {
  if (anyActive.value) tasks.value = await api.tasks().catch(() => tasks.value);
}, 1000);

onMounted(() => {
  void refreshAuth();
  void loadDashboard().catch((e) => notify.error(e));
});
</script>

<template>
  <div class="space-y-4">
    <UAlert
      v-if="taskWarnings.proxyExit.length"
      color="warning"
      variant="soft"
      icon="i-lucide-triangle-alert"
      title="代理出口重叠风险"
      :description="taskWarnings.proxyExit.join(' ')"
      data-testid="task-proxy-exit-warning"
    />
    <UAlert
      v-if="taskWarnings.sharedAccount.length"
      color="warning"
      variant="soft"
      icon="i-lucide-users-round"
      title="同一账号重复使用提醒"
      :description="taskWarnings.sharedAccount.join(' ')"
      data-testid="task-same-account-warning"
    />

    <UCard :ui="{ body: 'p-4 sm:p-5' }">
      <div class="space-y-4">
        <div class="grid gap-4 sm:grid-cols-2" data-testid="info-row">
          <UFormField label="已登录账号">
            <div class="flex items-center gap-2">
              <button
                type="button"
                class="relative flex h-8 w-full min-w-0 cursor-pointer items-center rounded-md bg-default ps-9 pe-2.5 py-1.5 text-left text-sm/5 text-highlighted ring ring-inset ring-accented outline-primary/25 transition-colors hover:bg-elevated focus-visible:outline-3 focus-visible:ring-primary"
                title="查看已登录账号"
                data-testid="account-count"
                @click="accountsOpen = true"
              >
                <span class="absolute inset-y-0 start-0 flex items-center ps-2.5">
                  <UIcon name="i-lucide-users-round" class="size-5 shrink-0 text-dimmed" />
                </span>
                <span v-if="auth?.logged_in" class="truncate">
                  已登录 {{ auth.accounts.length }} 个账号
                </span>
                <span v-else data-testid="login-state" class="truncate text-muted">未登录</span>
                <UIcon name="i-lucide-chevron-right" class="ms-auto size-4 shrink-0 text-dimmed" />
              </button>
              <UButton
                color="neutral"
                variant="outline"
                icon="i-lucide-user-plus"
                label="添加账号"
                data-testid="add-account"
                @click="addAccountOpen = true"
              />
            </div>
          </UFormField>
          <UFormField label="联系手机号（风控验证用）">
            <div class="flex items-center gap-2">
              <HistoryInput
                v-model="phone"
                history-key="contact-phone"
                :display-value="phoneDisplay"
                inputmode="tel"
                icon="i-lucide-smartphone"
                placeholder="请输入手机号"
                data-testid="contact-phone"
                class="min-w-0 flex-1"
              />
              <UButton
                :color="phoneAction.success ? 'success' : 'neutral'"
                :variant="phoneAction.success ? 'soft' : 'outline'"
                :icon="
                  phoneAction.loading
                    ? undefined
                    : phoneAction.success
                      ? 'i-lucide-circle-check'
                      : 'i-lucide-save'
                "
                :label="phoneAction.loading ? '保存中...' : phoneAction.success ? '已保存' : '保存'"
                :loading="phoneAction.loading"
                :disabled="phoneAction.loading || phoneAction.success || !phoneDirty"
                data-testid="save-phone"
                @click="savePhone"
              />
            </div>
          </UFormField>
        </div>

        <USeparator />

        <div class="space-y-3">
          <div
            class="flex flex-wrap items-center justify-between gap-2"
            data-testid="tasks-toolbar"
          >
            <p v-if="time" class="flex flex-wrap items-center gap-1.5 text-xs text-muted">
              <UIcon name="i-lucide-clock" class="size-3.5" />
              时间源：{{ time.source }}，偏移 {{ time.timeoffset.toFixed(3) }}s
              <UButton
                color="neutral"
                variant="link"
                size="xs"
                :icon="
                  syncTimeAction.loading
                    ? undefined
                    : syncTimeAction.success
                      ? 'i-lucide-circle-check'
                      : 'i-lucide-timer-reset'
                "
                :label="
                  syncTimeAction.loading ? '校时中...' : syncTimeAction.success ? '已校时' : '校时'
                "
                :loading="syncTimeAction.loading"
                :disabled="syncTimeAction.loading || syncTimeAction.success"
                data-testid="sync-time"
                @click="syncTime"
              />
            </p>
            <UButton
              color="neutral"
              variant="ghost"
              size="xs"
              :icon="
                refreshAction.loading
                  ? undefined
                  : refreshAction.success
                    ? 'i-lucide-circle-check'
                    : 'i-lucide-refresh-cw'
              "
              :label="
                refreshAction.loading ? '刷新中...' : refreshAction.success ? '已刷新' : '刷新列表'
              "
              :loading="refreshAction.loading"
              :disabled="refreshAction.loading || refreshAction.success"
              class="ml-auto"
              data-testid="refresh-tasks"
              @click="refreshList"
            />
          </div>

          <div
            v-if="tasks.length"
            class="grid gap-4 sm:grid-cols-2 xl:grid-cols-3"
            data-testid="tasks"
          >
            <UCard
              v-for="t in tasks"
              :key="t.id"
              class="cursor-pointer transition duration-150 hover:border-primary/50 hover:shadow-lg hover:ring-2 hover:ring-primary/15 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
              data-testid="task-card"
              tabindex="0"
              :ui="{ body: 'p-4' }"
              @click="openLogs(t)"
              @keydown.enter="openLogs(t)"
            >
              <div class="flex items-start justify-between gap-2">
                <div class="min-w-0 flex-1">
                  <h4
                    class="truncate text-sm font-semibold text-highlighted"
                    :title="t.project_name || t.name"
                    data-testid="task-activity-name"
                  >
                    {{ t.project_name || t.name }}
                  </h4>
                </div>
                <div class="flex shrink-0 items-center gap-1.5">
                  <UBadge
                    :color="STATUS_COLOR[t.status] ?? 'neutral'"
                    variant="subtle"
                    size="sm"
                    class="task-status"
                    :data-status="t.status"
                  >
                    {{ STATUS_TEXT[t.status] ?? t.status }}
                  </UBadge>
                  <UDropdownMenu :items="taskMenuItems(t)" :ui="{ content: 'min-w-40' }">
                    <UButton
                      color="neutral"
                      variant="ghost"
                      size="sm"
                      square
                      icon="i-lucide-ellipsis-vertical"
                      aria-label="任务菜单"
                      data-testid="task-menu"
                      @click.stop
                      @keydown.enter.stop
                    />
                    <template #item="{ item }">
                      <span
                        class="flex w-full items-center gap-2"
                        :data-testid="(item as { testId?: string }).testId"
                      >
                        <UIcon v-if="item.icon" :name="item.icon" class="size-4 shrink-0" />
                        <span>{{ item.label }}</span>
                      </span>
                    </template>
                  </UDropdownMenu>
                </div>
              </div>

              <dl
                class="mt-3 grid grid-cols-3 gap-x-3 gap-y-2 rounded-lg bg-elevated/60 p-3 text-xs"
                data-testid="task-card-info"
              >
                <div class="col-span-3 min-w-0">
                  <dt class="text-muted">票档</dt>
                  <dd
                    class="mt-0.5 truncate font-medium"
                    :title="t.ticket_display || t.name"
                    data-testid="task-ticket"
                  >
                    {{ t.ticket_display || t.name }}
                  </dd>
                </div>
                <div class="min-w-0">
                  <dt class="text-muted">购票人</dt>
                  <dd
                    class="mt-0.5 truncate font-medium"
                    :title="t.buyer || '-'"
                    data-testid="task-buyer"
                  >
                    {{ t.buyer || "-" }}
                  </dd>
                </div>
                <div class="min-w-0">
                  <dt class="text-muted">账号</dt>
                  <dd
                    class="mt-0.5 truncate font-medium"
                    :title="t.account_name || t.account_uid || '-'"
                    data-testid="task-account"
                  >
                    {{ t.account_name || t.account_uid || "-" }}
                  </dd>
                </div>
                <div class="min-w-0">
                  <dt class="text-muted">请求间隔</dt>
                  <dd class="mt-0.5 font-medium" data-testid="task-interval">
                    {{ t.interval_ms }}ms
                  </dd>
                </div>
              </dl>

              <div class="mt-3 flex flex-wrap items-center gap-2" data-testid="task-card-actions">
                <UButton
                  color="neutral"
                  variant="soft"
                  size="sm"
                  icon="i-lucide-pencil"
                  label="编辑任务"
                  data-testid="edit-task"
                  @click.stop="openEdit(t)"
                  @keydown.enter.stop
                />
                <UButton
                  v-if="isActive(t)"
                  color="warning"
                  :variant="taskActionStatus('stop', t.id) === 'success' ? 'solid' : 'soft'"
                  size="sm"
                  :icon="
                    taskActionStatus('stop', t.id) === 'loading'
                      ? undefined
                      : taskActionStatus('stop', t.id) === 'success'
                        ? 'i-lucide-circle-check'
                        : 'i-lucide-square'
                  "
                  :label="
                    taskActionStatus('stop', t.id) === 'loading'
                      ? '停止中...'
                      : taskActionStatus('stop', t.id) === 'success'
                        ? '已停止'
                        : '停止任务'
                  "
                  :loading="taskActionStatus('stop', t.id) === 'loading'"
                  :disabled="taskActionStatus('stop', t.id) !== 'idle'"
                  data-testid="stop-task"
                  @click.stop="stopTask(t)"
                  @keydown.enter.stop
                />
                <UButton
                  v-else
                  color="success"
                  :variant="taskActionStatus('start', t.id) === 'success' ? 'solid' : 'soft'"
                  size="sm"
                  :icon="
                    taskActionStatus('start', t.id) === 'loading'
                      ? undefined
                      : taskActionStatus('start', t.id) === 'success'
                        ? 'i-lucide-circle-check'
                        : 'i-lucide-play'
                  "
                  :label="
                    taskActionStatus('start', t.id) === 'loading'
                      ? '启动中...'
                      : taskActionStatus('start', t.id) === 'success'
                        ? '已开始'
                        : '开始任务'
                  "
                  :loading="taskActionStatus('start', t.id) === 'loading'"
                  :disabled="taskActionStatus('start', t.id) !== 'idle'"
                  data-testid="start-task"
                  @click.stop="startTask(t)"
                  @keydown.enter.stop
                />
              </div>

              <p
                v-if="t.result?.message"
                class="mt-3 rounded-md bg-elevated px-2.5 py-1.5 text-xs leading-relaxed text-muted"
              >
                {{ t.result.message }}
              </p>
              <div
                v-if="t.result?.payment?.payment_code_url"
                class="mt-3 flex items-center gap-3 rounded-xl border border-default bg-elevated/40 p-3"
                @click.stop
              >
                <div class="rounded-lg bg-white p-1.5 shadow-sm">
                  <QrImage :text="t.result.payment.payment_code_url" label="支付二维码" />
                </div>
                <div class="space-y-1">
                  <p class="text-sm font-medium text-highlighted">请尽快扫码支付</p>
                  <p class="text-xs text-muted">使用对应 App 完成支付</p>
                </div>
              </div>
              <UButton
                v-else-if="t.result?.payment?.payment_url"
                :to="t.result.payment.payment_url"
                external
                target="_blank"
                color="primary"
                variant="soft"
                size="sm"
                trailing-icon="i-lucide-external-link"
                class="mt-3"
                @click.stop
              >
                前往支付
              </UButton>
            </UCard>
            <button
              type="button"
              class="group flex min-h-44 flex-col items-center justify-center gap-2 rounded-lg border border-dashed border-default bg-elevated/20 p-4 text-sm font-medium text-muted transition hover:border-primary/60 hover:bg-primary/5 hover:text-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
              data-testid="add-task"
              @click="openAdd"
            >
              <span
                class="flex size-9 items-center justify-center rounded-full bg-elevated text-toned transition group-hover:bg-primary/10 group-hover:text-primary"
              >
                <UIcon name="i-lucide-plus" class="size-5" />
              </span>
              <span>添加任务</span>
            </button>
          </div>
          <div
            v-else
            data-testid="empty-tasks"
            class="flex flex-col items-center justify-center gap-3 rounded-xl border border-dashed border-default bg-elevated/30 px-6 py-12 text-center"
          >
            <UButton
              color="primary"
              icon="i-lucide-plus"
              label="添加任务"
              data-testid="add-task"
              @click="openAdd"
            />
            <p data-testid="empty-tasks-text" class="text-sm text-muted">还没有任务，请添加</p>
          </div>
        </div>
      </div>
    </UCard>

    <TaskModal
      v-if="editor"
      :key="editor.key"
      :mode="editor.mode"
      :accounts="auth?.accounts ?? []"
      :default-uid="defaultUid"
      :task="editor.task ?? null"
      :tasks="tasks"
      :settings="settings"
      @close="editor = null"
      @saved="onSaved"
    />
    <AccountListDialog
      v-if="accountsOpen"
      :accounts="auth?.accounts ?? []"
      :current-uid="auth?.uid ?? undefined"
      :action-status="accountActionStatus"
      @close="accountsOpen = false"
      @remove="removeAccount"
    />
    <AddAccountDialog
      v-if="addAccountOpen"
      @close="addAccountOpen = false"
      @auth="applyAuth"
      @notice="onAccountNotice"
    />
    <TaskLogDialog v-if="logTask" :key="logTask.id" :task="logTask" @close="logTask = null" />
  </div>
</template>
