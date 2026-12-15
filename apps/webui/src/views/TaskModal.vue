<script setup lang="ts">
import UAlert from "@nuxt/ui/components/Alert.vue";
import UBadge from "@nuxt/ui/components/Badge.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCheckbox from "@nuxt/ui/components/Checkbox.vue";
import UCheckboxGroup from "@nuxt/ui/components/CheckboxGroup.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import UModal from "@nuxt/ui/components/Modal.vue";
import type { ModalProps } from "@nuxt/ui/components/Modal.vue";
import USelect from "@nuxt/ui/components/Select.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import HistoryInput from "../components/HistoryInput.vue";
import {
  api,
  type AccountSummary,
  type Address,
  type PurchaseContext,
  type Settings,
  type TaskDraft,
  type TaskInfo,
} from "../lib/api.ts";
import { beijingNow, validateStartTime, yuan } from "../lib/format.ts";
import { useHistory } from "../lib/history.ts";
import { isProjectInputQueryable } from "../lib/projectInput.ts";
import { useProjectHistory } from "../lib/projectHistory.ts";
import { buildDraftWarnings, clashMaxPorts } from "../lib/taskWarnings.ts";
import {
  clearTaskDraft,
  readTaskDraft,
  writeTaskDraft,
  type TaskDraftCache,
} from "../lib/taskDraft.ts";

const props = defineProps<{
  mode: "add" | "edit";
  accounts: AccountSummary[];
  defaultUid?: string | null;
  task?: TaskInfo | null;
  tasks?: TaskInfo[];
  settings?: Settings;
}>();

const emit = defineEmits<{
  close: [];
  saved: [task: TaskInfo, ran?: boolean];
}>();

const projectHistory = useProjectHistory();
const buyerHistory = useHistory("task-buyer");
const telHistory = useHistory("task-tel");
const addressHistory = useHistory("task-address");

const cachedDraft = props.mode === "add" ? readTaskDraft() : null;

/** Default account UID used for a brand-new task. */
function defaultAccountUid(): string {
  return props.defaultUid || props.accounts[0]?.uid || "";
}

/** Returns whether a cached draft's selected account still exists in the account list. */
function isCachedAccountAvailable(draft: TaskDraftCache): boolean {
  return (
    !!draft.accountUid &&
    (props.accounts.length === 0 || props.accounts.some((a) => a.uid === draft.accountUid))
  );
}

const restoredDraft = cachedDraft && isCachedAccountAvailable(cachedDraft) ? cachedDraft : null;
const restoredCtx = restoredDraft?.ctx ?? null;
const restoredTicket =
  restoredDraft &&
  restoredDraft.ticketIndex != null &&
  restoredCtx &&
  restoredDraft.ticketIndex >= 0 &&
  restoredDraft.ticketIndex < restoredCtx.ticket_options.length
    ? restoredDraft.ticketIndex
    : undefined;
const restoredBuyerIdx =
  restoredDraft && restoredCtx
    ? restoredDraft.buyerIdx.filter((index) => {
        const n = Number(index);
        return Number.isInteger(n) && n >= 0 && n < restoredCtx.buyers.length;
      })
    : [];
const restoredAddressIndex =
  restoredDraft && restoredCtx && restoredCtx.addresses.length > 0
    ? Math.min(
        Math.max(Math.floor(restoredDraft.addressIndex), 0),
        restoredCtx.addresses.length - 1,
      )
    : 0;

const accountUid = ref(restoredDraft?.accountUid || props.task?.account_uid || defaultAccountUid());
const projectInput = ref(
  props.task?.project_input ||
    (props.task?.project_id ? String(props.task.project_id) : "") ||
    (restoredDraft ? restoredDraft.projectInput : ""),
);
const date = ref(props.task?.date ?? restoredDraft?.date ?? "");
const ctx = ref<PurchaseContext | null>(restoredCtx);
const ctxAccountUid = ref<string | null>(restoredCtx ? (restoredDraft?.accountUid ?? null) : null);
const ticketIndex = ref<number | undefined>(props.task ? props.task.ticket_index : restoredTicket);
const buyerIdx = ref<string[]>(
  props.task ? (props.task.buyer_indices ?? []).map(String) : restoredBuyerIdx,
);
const addressIndex = ref(props.task?.address_index ?? restoredAddressIndex);
const buyer = ref(
  props.task?.buyer || (restoredDraft ? restoredDraft.buyer : buyerHistory.latest.value),
);
const tel = ref(props.task?.tel || (restoredDraft ? restoredDraft.tel : telHistory.latest.value));
const timeStart = ref(props.task?.time_start ?? restoredDraft?.timeStart ?? "");
const intervalMs = ref(String(props.task?.interval_ms ?? restoredDraft?.intervalMs ?? 1000));
const retryLimit = ref(String(props.task?.retry_limit ?? restoredDraft?.retryLimit ?? 20));
const maxRounds = ref(
  props.task?.max_rounds != null
    ? String(props.task.max_rounds)
    : restoredDraft?.maxRounds != null
      ? String(restoredDraft.maxRounds)
      : undefined,
);
const prearm = ref(props.task?.prearm ?? restoredDraft?.prearm ?? true);
const notify = ref(props.task?.notify ?? restoredDraft?.notify ?? true);
const useClashProxy = ref(props.task?.use_clash_proxy ?? restoredDraft?.useClashProxy ?? false);
const clashPortLimit = computed(() => clashMaxPorts(props.settings ?? {}));
const draftWarningTask = computed(() => ({
  id: props.task?.id ?? -1,
  account_uid: accountUid.value,
  account_name: props.accounts.find((account) => account.uid === accountUid.value)?.name ?? "",
  use_clash_proxy: useClashProxy.value,
  clash_proxy_url: props.task?.clash_proxy_url ?? null,
  status: "idle",
}));
/** Computes contextual warnings for the currently edited draft task. */
const draftWarnings = computed(() =>
  buildDraftWarnings(props.tasks ?? [], draftWarningTask.value, props.settings ?? {}),
);
const loading = ref(false);
const saving = ref<"" | "save" | "run">("");
/** Whether a save or save-and-run action is currently in flight. */
const busy = computed(() => saving.value !== "");
const error = ref("");

/** Whether the task being edited is currently queued or running on the server. */
const editingActive = computed(
  () =>
    props.mode === "edit" && (props.task?.status === "running" || props.task?.status === "queued"),
);

/** Snapshot of add-task form values kept in sync with the cached draft. */
const draftSnapshot = computed<TaskDraftCache>(() => ({
  accountUid: accountUid.value,
  projectInput: projectInput.value,
  date: date.value,
  ctx: ctx.value,
  ticketIndex: ticketIndex.value ?? null,
  buyerIdx: [...buyerIdx.value],
  addressIndex: addressIndex.value,
  buyer: buyer.value,
  tel: tel.value,
  timeStart: timeStart.value,
  intervalMs: intervalMs.value,
  retryLimit: retryLimit.value,
  maxRounds: maxRounds.value ?? null,
  prearm: prearm.value,
  notify: notify.value,
  useClashProxy: useClashProxy.value,
}));

/** Suppresses draft persistence while the form is reset to defaults. */
let suppressPersist = false;

watch(
  draftSnapshot,
  (draft) => {
    if (props.mode !== "add" || suppressPersist) return;
    writeTaskDraft(draft);
  },
  { deep: true },
);

/** Resets the add-task form to defaults and clears its cached draft. */
function resetAddDraft() {
  suppressPersist = true;
  clearTaskDraft();
  if (autoQueryTimer) {
    clearTimeout(autoQueryTimer);
    autoQueryTimer = undefined;
  }
  accountUid.value = defaultAccountUid();
  projectInput.value = "";
  clearContext();
  lastAutoQueryKey = "";
  buyer.value = buyerHistory.latest.value;
  tel.value = telHistory.latest.value;
  timeStart.value = "";
  intervalMs.value = "1000";
  retryLimit.value = "20";
  maxRounds.value = undefined;
  prearm.value = true;
  notify.value = true;
  useClashProxy.value = false;
  error.value = "";
  nextTick(() => {
    suppressPersist = false;
  });
}

/** Options for the task account selector. */
const accountItems = computed(() =>
  props.accounts.map((a) => ({
    label: `${a.name}（UID ${a.uid}，Lv${a.level}）`,
    value: a.uid,
  })),
);

/** Options for the activity dropdown, labeled with activity name and ID. */
const projectOptions = computed(() =>
  projectHistory.items.value.map((p) => ({
    key: p.project_id,
    label: `${p.project_name}（ID ${p.project_id}）`,
    value: String(p.project_id),
  })),
);

/** Removes an activity from the recent-projects dropdown by its project id. */
function removeProjectOption(key: string | number) {
  const projectId = Number(key);
  if (!Number.isInteger(projectId)) return;
  projectHistory.remove(projectId);
}

/** Sentinel option value representing "all dates" (Reka Select forbids empty-string items). */
const ALL_DATES = "__all__";

/** Options for the sale-date filter, including an "all dates" entry and skipping blank dates. */
const dateItems = computed(() => [
  { label: "全部日期", value: ALL_DATES },
  ...(ctx.value?.sales_dates ?? [])
    .filter((d) => d.trim() !== "" && d !== ALL_DATES)
    .map((d) => ({ label: d, value: d })),
]);

/** Date selector model that maps the sentinel back to the empty "no filter" date. */
const dateModel = computed({
  get: () => date.value || ALL_DATES,
  set: (value?: string) => {
    date.value = !value || value === ALL_DATES ? "" : value;
  },
});

/** Options for the ticket tier selector. */
const ticketItems = computed(() =>
  (ctx.value?.ticket_options ?? []).map((t, i) => ({ label: t.display, value: i })),
);

/** Formats an address into the label shown in the selector and history. */
function formatAddress(a: Address): string {
  return `${a.name} ${a.phone} ${a.prov}${a.city}${a.area}${a.addr}`;
}

/** Options for the shipping address selector. */
const addressItems = computed(() =>
  (ctx.value?.addresses ?? []).map((a, i) => ({
    label: formatAddress(a),
    value: i,
  })),
);

/** Options for the real-name buyer checkbox group. */
const buyerItems = computed(() =>
  (ctx.value?.buyers ?? []).map((b, i) => ({
    label: b.name,
    value: String(i),
  })),
);

/** Extra test attribute forwarded to the dialog content element. */
const dialogContent = { "data-testid": "task-dialog" } as unknown as ModalProps["content"];

/** Accessible label and test id forwarded to the dialog close button. */
const dialogClose = {
  "aria-label": "关闭",
  "data-testid": "task-close",
} as unknown as ModalProps["close"];

const timeError = computed(() => validateStartTime(timeStart.value) ?? undefined);
const selectedTicket = computed(() =>
  ctx.value && ticketIndex.value != null
    ? (ctx.value.ticket_options[ticketIndex.value] ?? null)
    : null,
);
const saleStart = computed(() => selectedTicket.value?.sale_start ?? "");
const total = computed(() =>
  selectedTicket.value ? yuan(selectedTicket.value.price * Math.max(buyerIdx.value.length, 1)) : "",
);
const maxRoundsError = computed(() => {
  const raw = String(maxRounds.value ?? "").trim();
  if (!raw) return undefined;
  const n = Number(raw);
  return Number.isInteger(n) && n > 0 ? undefined : "轮次需为正整数";
});
const intervalError = computed(() => {
  const n = Number(intervalMs.value);
  return Number.isInteger(n) && n >= 1 ? undefined : "间隔需为正整数";
});
const retryLimitError = computed(() => {
  const n = Number(retryLimit.value);
  return Number.isInteger(n) && n >= 1 ? undefined : "重试次数需为正整数";
});
const canSubmit = computed(
  () =>
    !busy.value &&
    !loading.value &&
    !!accountUid.value &&
    !!ctx.value &&
    ctxAccountUid.value === accountUid.value &&
    ticketIndex.value != null &&
    buyerIdx.value.length > 0 &&
    !!ctx.value.addresses.length &&
    !!buyer.value.trim() &&
    !!tel.value.trim() &&
    !timeError.value &&
    !maxRoundsError.value &&
    !intervalError.value &&
    !retryLimitError.value,
);

/** Runs a form action with shared error capture. */
async function run(fn: () => Promise<void>) {
  error.value = "";
  try {
    await fn();
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e);
  }
}

const AUTO_QUERY_DELAY_MS = 500;
let autoQueryTimer: ReturnType<typeof setTimeout> | undefined;
let queryToken = 0;
let lastAutoQueryKey = "";

/** Clears project-dependent selections and ignores any in-flight lookup. */
function clearContext() {
  queryToken++;
  loading.value = false;
  ctx.value = null;
  ctxAccountUid.value = null;
  ticketIndex.value = undefined;
  buyerIdx.value = [];
  addressIndex.value = 0;
  date.value = "";
}

/** Captures current project-dependent selections before a context refresh. */
function selectionSnapshot() {
  return {
    ticket: ticketIndex.value,
    buyers: [...buyerIdx.value],
    address: addressIndex.value,
    ctx: ctx.value,
  };
}

/** Restores selections onto a refreshed context, matching ticket/buyer/address by identity when possible. */
function restoreSelection(
  result: PurchaseContext,
  previous: NonNullable<ReturnType<typeof selectionSnapshot>>,
) {
  const prevCtx = previous.ctx;
  if (!prevCtx) {
    ticketIndex.value =
      previous.ticket != null && previous.ticket < result.ticket_options.length
        ? previous.ticket
        : result.ticket_options.length
          ? 0
          : undefined;
    buyerIdx.value = previous.buyers.filter((i) => Number(i) < result.buyers.length);
    addressIndex.value = Math.min(previous.address, Math.max(result.addresses.length - 1, 0));
    return;
  }

  const prevTicket = previous.ticket != null ? prevCtx.ticket_options[previous.ticket] : undefined;
  const matchedTicket = prevTicket
    ? result.ticket_options.findIndex(
        (t) => t.id === prevTicket.id || t.display === prevTicket.display,
      )
    : -1;
  ticketIndex.value =
    matchedTicket >= 0
      ? matchedTicket
      : result.ticket_options.length
        ? Math.min(previous.ticket ?? 0, result.ticket_options.length - 1)
        : undefined;

  const selectedBuyerNames = previous.buyers
    .map((i) => prevCtx.buyers[Number(i)]?.name)
    .filter((name): name is string => typeof name === "string");
  buyerIdx.value = selectedBuyerNames
    .map((name) => result.buyers.findIndex((b) => b.name === name))
    .filter((i) => i >= 0)
    .map(String);

  const prevAddress = prevCtx.addresses[previous.address];
  const matchedAddress = prevAddress
    ? result.addresses.findIndex((a) => formatAddress(a) === formatAddress(prevAddress))
    : -1;
  addressIndex.value =
    matchedAddress >= 0
      ? matchedAddress
      : Math.min(previous.address, Math.max(result.addresses.length - 1, 0));

  if (date.value && result.sales_dates.length && !result.sales_dates.includes(date.value)) {
    date.value = "";
  }
}

/** Queries the selected account's project context; optionally preserves current selection. */
const query = (keepSelection = false) =>
  run(async () => {
    if (autoQueryTimer) {
      clearTimeout(autoQueryTimer);
      autoQueryTimer = undefined;
    }
    if (!accountUid.value) throw new Error("请先选择账号");
    if (!projectInput.value.trim()) throw new Error("请输入活动链接或 ID");
    const token = ++queryToken;
    loading.value = true;
    try {
      const result = await api.project(
        projectInput.value.trim(),
        date.value || undefined,
        accountUid.value,
      );
      if (token !== queryToken) return;
      const previous = keepSelection ? selectionSnapshot() : null;
      ctx.value = result;
      ctxAccountUid.value = accountUid.value;
      lastAutoQueryKey = `${accountUid.value}|${projectInput.value.trim()}`;
      projectHistory.add({
        project_id: result.project_id,
        project_name: result.project_name,
      });
      if (previous) {
        restoreSelection(result, previous);
      } else {
        ticketIndex.value = result.ticket_options.length ? 0 : undefined;
        buyerIdx.value = [];
        const cachedAddress = addressHistory.latest.value;
        const cachedIndex = result.addresses.findIndex((a) => formatAddress(a) === cachedAddress);
        addressIndex.value = cachedIndex >= 0 ? cachedIndex : 0;
      }
    } catch (e) {
      if (token !== queryToken) return;
      if (!keepSelection) {
        ctx.value = null;
        ctxAccountUid.value = null;
      }
      throw e;
    } finally {
      if (token === queryToken) loading.value = false;
    }
  });

/** Auto-queries once the input is a complete activity id/link and account is selected. */
function scheduleAutoQuery() {
  if (autoQueryTimer) {
    clearTimeout(autoQueryTimer);
    autoQueryTimer = undefined;
  }
  const input = projectInput.value.trim();
  if (!isProjectInputQueryable(input)) {
    clearContext();
    error.value = "";
    lastAutoQueryKey = "";
    return;
  }
  if (!accountUid.value) return;
  const key = `${accountUid.value}|${input}`;
  if (key === lastAutoQueryKey) return;
  autoQueryTimer = setTimeout(() => {
    autoQueryTimer = undefined;
    lastAutoQueryKey = `${accountUid.value}|${projectInput.value.trim()}`;
    void query(true);
  }, AUTO_QUERY_DELAY_MS);
}

watch([projectInput, accountUid], scheduleAutoQuery);

/** Closes the modal when the underlying dialog requests it (escape or overlay click). */
function onOpenChange(open: boolean) {
  if (!open) emit("close");
}

/** Fills the start time with the selected ticket's sale start when available. */
function applySaleStart() {
  if (saleStart.value) timeStart.value = saleStart.value;
}

/** Fills the start time with Beijing time ten seconds from now. */
function fillNow() {
  timeStart.value = beijingNow(10);
}

/** Submits the draft to create or update the task; edit mode optionally starts it after saving. */
const submit = (runAfterSave = false) =>
  run(async () => {
    if (!ctx.value || ticketIndex.value == null) throw new Error("请先查询活动并选择票档");
    if (!canSubmit.value) throw new Error("请完整填写任务信息");
    saving.value = runAfterSave ? "run" : "save";
    try {
      const draft: TaskDraft = {
        account_uid: accountUid.value,
        project_input: projectInput.value.trim(),
        project_id: ctx.value.project_id,
        ticket_index: ticketIndex.value,
        buyer_indices: buyerIdx.value.map(Number),
        address_index: addressIndex.value,
        buyer: buyer.value.trim(),
        tel: tel.value.trim(),
        time_start: timeStart.value.trim(),
        interval_ms: Number(intervalMs.value),
        retry_limit: Number(retryLimit.value),
        notify: notify.value,
        prearm: prearm.value,
        use_clash_proxy: useClashProxy.value,
      };
      if (date.value) draft.date = date.value;
      if (maxRounds.value != null && String(maxRounds.value).trim() !== "") {
        draft.max_rounds = Number(maxRounds.value);
      }
      let saved: TaskInfo;
      if (props.mode === "edit" && props.task) {
        saved = await api.updateTask(props.task.id, draft);
        if (runAfterSave) saved = await api.startTask(props.task.id);
      } else {
        saved = (await api.createTask(draft)).task;
      }
      buyerHistory.add(buyer.value);
      telHistory.add(tel.value);
      const selectedAddress = ctx.value.addresses[addressIndex.value];
      if (selectedAddress) addressHistory.add(formatAddress(selectedAddress));
      if (props.mode === "add") resetAddDraft();
      emit("saved", saved, runAfterSave);
    } finally {
      saving.value = "";
    }
  });

onMounted(() => {
  if (props.mode === "edit" && projectInput.value && accountUid.value) {
    query(true);
    return;
  }
  if (
    props.mode === "add" &&
    !ctx.value &&
    accountUid.value &&
    isProjectInputQueryable(projectInput.value)
  ) {
    scheduleAutoQuery();
  }
});

onBeforeUnmount(() => {
  if (autoQueryTimer) clearTimeout(autoQueryTimer);
  queryToken++;
});
</script>

<template>
  <UModal
    :open="true"
    :portal="false"
    :title="mode === 'add' ? '添加任务' : '编辑任务'"
    :content="dialogContent"
    :close="dialogClose"
    :ui="{ overlay: 'z-50', content: 'max-w-3xl z-50' }"
    @update:open="onOpenChange"
  >
    <template #body>
      <div class="space-y-4">
        <UAlert
          v-if="error"
          color="error"
          variant="soft"
          icon="i-lucide-circle-alert"
          :title="error"
          role="alert"
        />
        <UAlert
          v-if="editingActive"
          color="warning"
          variant="soft"
          icon="i-lucide-triangle-alert"
          title="任务正在运行"
          description="保存修改会停止当前运行；点击“保存并运行”将按新配置立即重新开始。"
          data-testid="edit-running-alert"
        />
        <UAlert
          v-if="!accounts.length"
          color="warning"
          variant="soft"
          icon="i-lucide-triangle-alert"
          title="还没有可用账号"
          description="请先关闭弹窗并在页面上方登录账号。"
        />

        <section class="space-y-3">
          <div class="flex items-center gap-2 text-sm font-semibold text-highlighted">
            <UIcon name="i-lucide-user-round-check" class="size-4 text-primary" />
            账号与活动
          </div>
          <div class="grid gap-4 sm:grid-cols-2">
            <UFormField label="抢票账号">
              <USelect
                v-model="accountUid"
                :items="accountItems"
                placeholder="请选择账号"
                icon="i-lucide-user-round"
                class="w-full"
                data-testid="task-account-select"
              />
            </UFormField>
            <UFormField label="活动链接或 ID">
              <div class="flex items-center gap-2">
                <HistoryInput
                  v-model="projectInput"
                  :options="projectOptions"
                  class="min-w-0 flex-1"
                  icon="i-lucide-link"
                  placeholder="https://show.bilibili.com/platform/detail.html?id=..."
                  data-testid="project-input"
                  @keydown.enter.prevent="query()"
                  @remove-option="removeProjectOption"
                />
                <UButton
                  color="primary"
                  variant="soft"
                  icon="i-lucide-search"
                  :loading="loading"
                  :disabled="loading || !projectInput.trim() || !accountUid"
                  data-testid="project-query"
                  @click="query()"
                >
                  {{ loading ? "查询中..." : "查询" }}
                </UButton>
              </div>
            </UFormField>
          </div>
        </section>

        <template v-if="ctx">
          <div
            class="flex flex-wrap items-center gap-2 rounded-xl border border-default bg-elevated/50 px-3 py-2"
          >
            <UIcon name="i-lucide-party-popper" class="size-4 text-primary" />
            <a
              :href="ctx.project_url"
              target="_blank"
              rel="noopener"
              class="text-sm font-medium text-primary hover:underline"
              >{{ ctx.project_name }}</a
            >
            <UBadge v-if="ctx.is_hot_project" color="error" variant="subtle" size="sm">
              热门项目
            </UBadge>
          </div>

          <div class="grid gap-4 sm:grid-cols-2">
            <UFormField v-if="ctx.sales_dates.length" label="日期">
              <USelect
                v-model="dateModel"
                :items="dateItems"
                class="w-full"
                data-testid="date-select"
                @change="query(true)"
              />
            </UFormField>
            <UFormField label="票档">
              <USelect
                v-model="ticketIndex"
                :items="ticketItems"
                placeholder="请选择票档"
                class="w-full"
                data-testid="ticket-select"
              />
            </UFormField>
          </div>

          <p v-if="selectedTicket?.sale_start" class="flex items-center gap-1.5 text-xs text-muted">
            <UIcon name="i-lucide-clock-3" class="size-3.5" />
            票档起售时间：{{ selectedTicket.sale_start }}
          </p>

          <UFormField label="实名购票人">
            <div class="rounded-xl border border-default bg-elevated/30 p-3">
              <UCheckboxGroup
                v-model="buyerIdx"
                :items="buyerItems"
                orientation="horizontal"
                legend="选择购票人"
                :ui="{
                  fieldset: 'grid gap-2 grid-cols-[repeat(auto-fill,minmax(6.5rem,1fr))]',
                  item: 'min-w-0',
                  legend: 'text-xs font-medium text-muted',
                }"
              />
              <p v-if="!ctx.buyers.length" class="text-xs text-muted">
                账号下没有实名购票人，请先在 B 站添加。
              </p>
            </div>
          </UFormField>

          <div class="grid gap-4 sm:grid-cols-2">
            <UFormField label="收货地址">
              <USelect
                v-model="addressIndex"
                :items="addressItems"
                placeholder="请选择收货地址"
                class="w-full"
                data-testid="address-select"
              />
            </UFormField>
            <div class="grid grid-cols-2 gap-3">
              <UFormField label="联系人姓名">
                <HistoryInput
                  v-model="buyer"
                  history-key="task-buyer"
                  icon="i-lucide-user"
                  data-testid="buyer-name"
                  class="w-full"
                />
              </UFormField>
              <UFormField label="联系人电话">
                <HistoryInput
                  v-model="tel"
                  history-key="task-tel"
                  inputmode="tel"
                  icon="i-lucide-phone"
                  data-testid="buyer-tel"
                  class="w-full"
                />
              </UFormField>
            </div>
          </div>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <p v-if="!ctx.addresses.length" class="text-xs text-warning">
              账号下没有收货地址，请先在 B 站添加。
            </p>
            <p v-if="total" class="ml-auto text-xs text-muted">
              合计 <span class="text-sm font-semibold text-primary">{{ total }}</span>
            </p>
          </div>
        </template>

        <section class="space-y-3">
          <div class="flex items-center gap-2 text-sm font-semibold text-highlighted">
            <UIcon name="i-lucide-sliders-horizontal" class="size-4 text-primary" />
            抢票参数
          </div>
          <div class="grid gap-4 sm:grid-cols-2">
            <UFormField
              label="开抢时间（北京时间，留空立即开始）"
              :error="timeError"
              class="sm:col-span-2"
            >
              <UInput
                v-model="timeStart"
                icon="i-lucide-calendar-clock"
                placeholder="2026-10-01 12:00:00"
                data-testid="time-start"
                class="w-full"
              />
              <div class="mt-2 flex flex-wrap gap-2">
                <UButton
                  color="neutral"
                  variant="soft"
                  size="xs"
                  icon="i-lucide-timer"
                  data-testid="fill-now"
                  @click="fillNow"
                >
                  10 秒后
                </UButton>
                <UButton
                  color="neutral"
                  variant="soft"
                  size="xs"
                  icon="i-lucide-clock-arrow-up"
                  :disabled="!saleStart"
                  data-testid="use-sale-start"
                  @click="applySaleStart"
                >
                  使用起售时间
                </UButton>
              </div>
            </UFormField>
            <UFormField label="请求间隔（毫秒）" :error="intervalError">
              <UInput
                v-model="intervalMs"
                type="number"
                min="1"
                data-testid="interval-ms"
                class="w-full"
              />
            </UFormField>
            <UFormField label="单轮重试次数" :error="retryLimitError">
              <UInput
                v-model="retryLimit"
                type="number"
                min="1"
                data-testid="retry-limit"
                class="w-full"
              />
            </UFormField>
            <UFormField label="最大轮次（留空不限）" :error="maxRoundsError">
              <UInput
                v-model="maxRounds"
                type="number"
                min="1"
                data-testid="max-rounds"
                class="w-full"
              />
            </UFormField>
          </div>

          <div
            class="flex flex-wrap gap-x-6 gap-y-2 rounded-xl border border-default bg-elevated/30 p-3"
          >
            <UCheckbox
              v-model="prearm"
              label="开抢前预热（登录/项目/连接/校时）"
              data-testid="prearm"
            />
            <UCheckbox v-model="notify" label="成功后推送" data-testid="notify" />
            <UCheckbox
              v-model="useClashProxy"
              label="使用 Clash 节点独立出口（每个账号固定独立端口）"
              data-testid="use-clash-proxy"
            />
          </div>
          <p
            v-if="useClashProxy"
            class="text-xs leading-relaxed text-muted"
            data-testid="clash-port-hint"
          >
            Clash 模式最多使用
            {{ clashPortLimit }}
            个节点端口；同一账号固定使用同一端口，不同账号优先分配不同端口，超出上限时复用当前并发占用最少的端口。
          </p>
          <div
            v-if="draftWarnings.proxyExit.length || draftWarnings.sharedAccount.length"
            class="space-y-2"
            data-testid="task-modal-warnings"
          >
            <UAlert
              v-if="draftWarnings.proxyExit.length"
              color="warning"
              variant="soft"
              icon="i-lucide-triangle-alert"
              title="代理出口重叠风险"
              :description="draftWarnings.proxyExit.join(' ')"
              data-testid="modal-proxy-exit-warning"
            />
            <UAlert
              v-if="draftWarnings.sharedAccount.length"
              color="warning"
              variant="soft"
              icon="i-lucide-users-round"
              title="同一账号重复使用提醒"
              :description="draftWarnings.sharedAccount.join(' ')"
              data-testid="modal-same-account-warning"
            />
          </div>
        </section>
      </div>
    </template>

    <template #footer>
      <div class="flex w-full items-center justify-between gap-2">
        <UButton
          v-if="mode === 'add'"
          color="neutral"
          variant="ghost"
          icon="i-lucide-eraser"
          label="清空"
          :disabled="loading || busy"
          data-testid="task-clear"
          @click="resetAddDraft"
        />
        <div class="ml-auto flex items-center gap-2">
          <UButton
            color="neutral"
            variant="outline"
            label="取消"
            data-testid="task-cancel"
            @click="emit('close')"
          />
          <UButton
            :color="mode === 'edit' ? 'neutral' : 'primary'"
            :variant="mode === 'edit' ? 'outline' : 'solid'"
            icon="i-lucide-check"
            :loading="saving === 'save'"
            :disabled="!canSubmit"
            data-testid="task-submit"
            @click="submit()"
          >
            {{ saving === "save" ? "保存中..." : mode === "add" ? "确认添加" : "保存修改" }}
          </UButton>
          <UButton
            v-if="mode === 'edit'"
            color="primary"
            icon="i-lucide-play"
            :loading="saving === 'run'"
            :disabled="!canSubmit"
            data-testid="task-submit-run"
            @click="submit(true)"
          >
            {{ saving === "run" ? "保存中..." : "保存并运行" }}
          </UButton>
        </div>
      </div>
    </template>
  </UModal>
</template>
