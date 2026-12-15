<script setup lang="ts">
import UBadge from "@nuxt/ui/components/Badge.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UCheckbox from "@nuxt/ui/components/Checkbox.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import USelect from "@nuxt/ui/components/Select.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api, type LogEvent } from "../lib/api.ts";
import {
  appendEvents,
  createLogBatcher,
  eventLevel,
  filterEvents,
  formatEvent,
  subscribeLogs,
  type LogBatcher,
} from "../lib/logs.ts";

const events = ref<LogEvent[]>([]);
const state = ref<"connecting" | "open" | "error">("connecting");
const task = ref(0);
const text = ref("");
const follow = ref(true);
const box = ref<HTMLElement | null>(null);
let stop: (() => void) | undefined;
let batcher: LogBatcher | undefined;

const STATE_TEXT = { connecting: "连接中", open: "实时", error: "重连中" } as const;
const STATE_COLOR = { connecting: "info", open: "success", error: "warning" } as const;
const LEVEL_CLASS = {
  info: "text-muted",
  success: "text-success",
  warn: "text-warning",
  error: "text-error",
} as const;

const shown = computed(() =>
  filterEvents(events.value, { task: task.value || null, text: text.value }),
);
const taskIds = computed(() => [
  ...new Set(events.value.map((e) => e.task_id).filter((t): t is number => t != null)),
]);
const taskItems = computed(() => [
  { label: "全部任务", value: 0 },
  ...taskIds.value.map((id) => ({ label: `#${id}`, value: id })),
]);

watch(shown, async () => {
  if (!follow.value) return;
  await nextTick();
  box.value?.scrollTo({ top: box.value.scrollHeight });
});

/** Clears the visible log list and discards events buffered for the next flush. */
function clearLogs() {
  batcher?.cancel();
  events.value = [];
}

onMounted(() => {
  batcher = createLogBatcher((batch) => {
    events.value = appendEvents(events.value, batch);
  });
  stop = subscribeLogs(
    api.logStreamUrl(),
    (ev) => batcher?.push(ev),
    (s) => (state.value = s),
  );
});
onBeforeUnmount(() => {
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
    >
      <div v-for="e in shown" :key="e.seq" class="log-line" :class="LEVEL_CLASS[eventLevel(e)]">
        {{ formatEvent(e) }}
      </div>
      <div v-if="!shown.length" class="py-8 text-center text-muted">暂无日志</div>
    </div>
  </div>
</template>
