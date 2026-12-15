<script setup lang="ts">
import UBadge from "@nuxt/ui/components/Badge.vue";
import UModal from "@nuxt/ui/components/Modal.vue";
import type { ModalProps } from "@nuxt/ui/components/Modal.vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api, type LogEvent, type TaskInfo } from "../lib/api.ts";
import {
  appendEvents,
  createLogBatcher,
  eventLevel,
  filterEvents,
  formatEvent,
  LOG_PAGE_SIZE,
  subscribeLogs,
  type LogBatcher,
} from "../lib/logs.ts";

const props = defineProps<{ task: TaskInfo }>();
const emit = defineEmits<{ close: [] }>();

const events = ref<LogEvent[]>([]);
const state = ref<"connecting" | "open" | "error">("connecting");
const box = ref<HTMLElement | null>(null);
let stop: (() => void) | undefined;
let batcher: LogBatcher | undefined;
let disposed = false;

const STATE_TEXT = { connecting: "连接中", open: "实时", error: "重连中" } as const;
const STATE_COLOR = { connecting: "info", open: "success", error: "warning" } as const;
const LEVEL_CLASS = {
  info: "text-muted",
  success: "text-success",
  warn: "text-warning",
  error: "text-error",
} as const;

/** Extra test attribute forwarded to the dialog content element. */
const dialogContent = { "data-testid": "task-log-dialog" } as unknown as ModalProps["content"];

/** Accessible label and test id forwarded to the dialog close button. */
const dialogClose = {
  "aria-label": "关闭任务日志",
  "data-testid": "task-log-close",
} as unknown as ModalProps["close"];

const shown = computed(() => filterEvents(events.value, { task: props.task.id }));

watch(shown, async () => {
  await nextTick();
  box.value?.scrollTo({ top: box.value.scrollHeight });
});

/** Closes the dialog when the underlying modal requests it. */
function onOpenChange(open: boolean) {
  if (!open) emit("close");
}

onMounted(async () => {
  let latestSeq: number | undefined;
  try {
    const page = await api.logs({ task: props.task.id, limit: LOG_PAGE_SIZE });
    latestSeq = page.latest_seq;
    events.value = appendEvents(events.value, page.events);
  } catch {
    // Live SSE below can still populate the dialog if the snapshot request fails.
  }
  if (disposed) return;
  batcher = createLogBatcher((batch) => {
    events.value = appendEvents(events.value, batch);
  });
  stop = subscribeLogs(
    api.logStreamUrl(props.task.id, latestSeq),
    (ev) => {
      if (ev.task_id === props.task.id) batcher?.push(ev);
    },
    (s) => (state.value = s),
  );
});

onBeforeUnmount(() => {
  disposed = true;
  stop?.();
  batcher?.cancel();
});
</script>

<template>
  <UModal
    :open="true"
    :portal="false"
    :title="`任务日志 #${task.id}`"
    :description="task.project_name || task.name"
    :content="dialogContent"
    :close="dialogClose"
    :ui="{ overlay: 'z-50', content: 'max-w-4xl z-50' }"
    @update:open="onOpenChange"
  >
    <template #actions>
      <div class="me-8 flex items-center gap-2">
        <UBadge :color="STATE_COLOR[state]" variant="subtle" size="sm" data-testid="task-log-state">
          {{ STATE_TEXT[state] }}
        </UBadge>
      </div>
    </template>

    <template #body>
      <div
        ref="box"
        class="log-panel h-[60vh] overflow-auto rounded-xl border border-default bg-elevated/60 p-3"
        data-testid="task-log"
      >
        <div
          v-for="e in shown"
          :key="e.seq"
          class="log-line"
          :class="LEVEL_CLASS[eventLevel(e)]"
          data-testid="task-log-line"
        >
          {{ formatEvent(e) }}
        </div>
        <div v-if="!shown.length" class="py-8 text-center text-muted">暂无日志</div>
      </div>
    </template>
  </UModal>
</template>
