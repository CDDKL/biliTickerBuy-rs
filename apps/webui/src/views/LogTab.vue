<script setup lang="ts">
import UBadge from "@nuxt/ui/components/Badge.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UCheckbox from "@nuxt/ui/components/Checkbox.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import USelect from "@nuxt/ui/components/Select.vue";
import { useResizeObserver } from "@vueuse/core";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api, type LogEvent } from "../lib/api.ts";
import {
  appendEvents,
  createLogBatcher,
  eventLevel,
  formatEvent,
  LOG_PAGE_SIZE,
  LOG_ROW_HEIGHT,
  matchesLogFilter,
  prependEvents,
  subscribeLogs,
  visibleLogRows,
  type LogBatcher,
} from "../lib/logs.ts";

const PAGE_SIZE = LOG_PAGE_SIZE;
const LOAD_AHEAD_PX = 400;

const loaded = ref<LogEvent[]>([]);
const total = ref(0);
const capacity = ref(5000);
const taskIds = ref<number[]>([]);
const state = ref<"connecting" | "open" | "error">("connecting");
const loadingInitial = ref(true);
const loadingOlder = ref(false);
const task = ref(0);
const text = ref("");
const follow = ref(true);
const box = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const viewportHeight = ref(400);
let stop: (() => void) | undefined;
let batcher: LogBatcher | undefined;
let fetchSeq = 0;
let streamSeq = 0;
let searchTimer: ReturnType<typeof setTimeout> | undefined;

const STATE_TEXT = { connecting: "连接中", open: "实时", error: "重连中" } as const;
const STATE_COLOR = { connecting: "info", open: "success", error: "warning" } as const;
const LEVEL_CLASS = {
  info: "text-muted",
  success: "text-success",
  warn: "text-warning",
  error: "text-error",
} as const;

const taskItems = computed(() => [
  { label: "全部任务", value: 0 },
  ...taskIds.value.map((id) => ({ label: `#${id}`, value: id })),
]);
const visibleRows = computed(() =>
  visibleLogRows(loaded.value, total.value, scrollTop.value, viewportHeight.value),
);
const unloadedCount = computed(() => Math.max(0, total.value - loaded.value.length));

/** Returns the active filter values in API query form. */
function currentFilters() {
  const query = text.value.trim();
  return { task: task.value || undefined, text: query || undefined };
}

/** Updates the measured viewport height used to window virtual rows. */
function syncViewport() {
  if (!box.value) return;
  viewportHeight.value = box.value.clientHeight || 400;
  scrollTop.value = box.value.scrollTop;
}

/** Updates scroll state and pages in older logs when the viewport nears the loaded boundary. */
function onScroll() {
  if (!box.value) return;
  scrollTop.value = box.value.scrollTop;
  maybeLoadOlder();
}

/** Jumps the log viewport to the newest virtual row. */
function scrollToBottom() {
  if (!box.value) return;
  box.value.scrollTop = Math.max(box.value.scrollHeight, total.value * LOG_ROW_HEIGHT);
  syncViewport();
}

/** Waits for the spacer height to render, then scrolls to the newest row. */
async function scrollToBottomAfterRender() {
  await nextTick();
  scrollToBottom();
}

/** Requests older pending rows when the viewport approaches the unloaded history area. */
function loadOlder() {
  if (loadingOlder.value || loadingInitial.value) return;
  if (total.value <= loaded.value.length) return;
  const first = loaded.value[0];
  if (!first) return;
  const fetchId = fetchSeq;
  const filters = currentFilters();
  loadingOlder.value = true;
  let continueLoading = false;
  void (async () => {
    try {
      const page = await api.logs({ ...filters, before: first.seq, limit: PAGE_SIZE });
      if (fetchId !== fetchSeq) return;
      capacity.value = page.capacity;
      taskIds.value = page.task_ids;
      loaded.value = prependEvents(loaded.value, page.events);
      total.value = page.has_more ? Math.max(page.total, loaded.value.length) : loaded.value.length;
      continueLoading = page.has_more && page.events.length > 0;
      await nextTick();
      syncViewport();
    } catch {
      continueLoading = false;
    } finally {
      if (fetchId === fetchSeq) {
        loadingOlder.value = false;
        if (continueLoading) maybeLoadOlder();
      }
    }
  })();
}

/** Triggers an older page request when the scroll position enters the load-ahead zone. */
function maybeLoadOlder() {
  if (loadingOlder.value || loadingInitial.value) return;
  if (total.value <= loaded.value.length || !loaded.value.length) return;
  const boundary = unloadedCount.value * LOG_ROW_HEIGHT;
  if (scrollTop.value <= boundary + LOAD_AHEAD_PX) loadOlder();
}

/** Appends a live batch matching the active filters and advances the total count. */
function appendLive(batch: LogEvent[], streamId: number) {
  if (streamId !== streamSeq) return;
  const matching = batch.filter((ev) => matchesLogFilter(ev, currentFilters()));
  if (!matching.length) return;
  loaded.value = appendEvents(loaded.value, matching, capacity.value);
  total.value = Math.min(
    capacity.value,
    Math.max(total.value + matching.length, loaded.value.length),
  );
  if (loaded.value.length > total.value) {
    loaded.value = loaded.value.slice(loaded.value.length - total.value);
  }
  const ids = new Set(taskIds.value);
  for (const ev of matching) {
    if (ev.task_id != null) ids.add(ev.task_id);
  }
  if (ids.size !== taskIds.value.length) taskIds.value = [...ids].sort((a, b) => a - b);
  if (follow.value) void scrollToBottomAfterRender();
}

/** Fetches the newest page for the current filters and reconnects the live stream after it. */
async function reload() {
  const fetchId = ++fetchSeq;
  const streamId = ++streamSeq;
  if (searchTimer !== undefined) {
    clearTimeout(searchTimer);
    searchTimer = undefined;
  }
  stop?.();
  stop = undefined;
  batcher?.cancel();
  batcher = undefined;
  loadingOlder.value = false;
  loadingInitial.value = true;
  loaded.value = [];
  total.value = 0;
  scrollTop.value = 0;
  state.value = "connecting";
  const filters = currentFilters();
  try {
    const page = await api.logs({ ...filters, limit: PAGE_SIZE });
    if (fetchId !== fetchSeq) return;
    capacity.value = page.capacity;
    taskIds.value = page.task_ids;
    loaded.value = page.events;
    total.value = Math.max(page.events.length, page.total);
    const nextBatcher = createLogBatcher((batch) => appendLive(batch, streamId));
    batcher = nextBatcher;
    stop = subscribeLogs(
      api.logStreamUrl(filters.task, page.latest_seq),
      (ev) => nextBatcher.push(ev),
      (s) => {
        if (streamId === streamSeq) state.value = s;
      },
    );
    loadingInitial.value = false;
    await nextTick();
    if (fetchId !== fetchSeq) return;
    syncViewport();
    if (follow.value) scrollToBottom();
  } catch {
    if (fetchId !== fetchSeq) return;
    loadingInitial.value = false;
    state.value = "error";
  }
}

/** Clears the visible log list and discards events buffered for the next flush. */
function clearLogs() {
  if (!loadingInitial.value) fetchSeq++;
  loadingInitial.value = false;
  loadingOlder.value = false;
  batcher?.cancel();
  loaded.value = [];
  total.value = 0;
  scrollTop.value = 0;
  if (box.value) box.value.scrollTop = 0;
}

useResizeObserver(box, syncViewport);

watch(follow, (on) => {
  // Re-enabling follow jumps back to the newest row.
  if (on) void scrollToBottomAfterRender();
});
watch(task, () => {
  void reload();
});
watch(text, () => {
  if (searchTimer !== undefined) clearTimeout(searchTimer);
  searchTimer = setTimeout(() => {
    searchTimer = undefined;
    void reload();
  }, 200);
});

onMounted(() => {
  void reload();
});
onBeforeUnmount(() => {
  fetchSeq++;
  streamSeq++;
  if (searchTimer !== undefined) clearTimeout(searchTimer);
  stop?.();
  batcher?.cancel();
});
</script>

<template>
  <div class="space-y-4">
    <UCard :ui="{ body: 'p-3 sm:p-4' }">
      <div class="flex flex-wrap items-center gap-3">
        <UBadge :color="STATE_COLOR[state]" variant="subtle" size="sm" data-testid="log-state">
          {{ STATE_TEXT[state] }}
        </UBadge>
        <USelect
          v-model="task"
          :items="taskItems"
          icon="i-lucide-list-filter"
          aria-label="任务筛选"
          class="w-36"
        />
        <UInput
          v-model="text"
          icon="i-lucide-search"
          placeholder="搜索日志"
          class="min-w-48 flex-1"
        />
        <UCheckbox v-model="follow" label="自动滚动" />
        <UButton
          color="neutral"
          variant="outline"
          icon="i-lucide-trash-2"
          label="清屏"
          @click="clearLogs"
        />
      </div>
    </UCard>

    <div
      ref="box"
      class="log-panel max-h-[65vh] min-h-64 overflow-auto rounded-xl border border-default bg-elevated/60 p-3"
      data-testid="log"
      @scroll.passive="onScroll"
    >
      <div v-if="!total && loadingInitial" class="py-8 text-center text-muted">加载中…</div>
      <div v-else-if="!total" class="py-8 text-center text-muted">暂无日志</div>
      <div
        v-else
        class="relative"
        :style="{ height: `${total * LOG_ROW_HEIGHT}px` }"
        data-testid="log-spacer"
      >
        <div
          v-for="row in visibleRows"
          :key="row.event.seq"
          class="log-line log-row absolute inset-x-0 top-0"
          :class="LEVEL_CLASS[eventLevel(row.event)]"
          :style="{
            height: `${LOG_ROW_HEIGHT}px`,
            lineHeight: `${LOG_ROW_HEIGHT}px`,
            transform: `translateY(${row.index * LOG_ROW_HEIGHT}px)`,
          }"
          :title="formatEvent(row.event)"
          data-testid="log-line"
        >
          {{ formatEvent(row.event) }}
        </div>
      </div>
    </div>
  </div>
</template>
