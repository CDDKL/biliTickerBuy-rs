<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api, type LogEvent } from "../lib/api.ts";
import { appendEvent, eventLevel, filterEvents, formatEvent, subscribeLogs } from "../lib/logs.ts";

const events = ref<LogEvent[]>([]);
const state = ref<"connecting" | "open" | "error">("connecting");
const task = ref<number | null>(null);
const text = ref("");
const follow = ref(true);
const box = ref<HTMLElement | null>(null);
let stop: (() => void) | undefined;

const shown = computed(() => filterEvents(events.value, { task: task.value, text: text.value }));
const taskIds = computed(() => [
  ...new Set(events.value.map((e) => e.task_id).filter((t): t is number => t != null)),
]);
watch(shown, async () => {
  if (!follow.value) return;
  await nextTick();
  box.value?.scrollTo({ top: box.value.scrollHeight });
});
onMounted(() => {
  stop = subscribeLogs(
    api.logStreamUrl(),
    (ev) => (events.value = appendEvent(events.value, ev)),
    (s) => (state.value = s),
  );
});
onBeforeUnmount(() => stop?.());
</script>

<template>
  <div class="card">
    <div class="row">
      <span class="badge" data-testid="log-state">{{
        { connecting: "连接中", open: "实时", error: "重连中" }[state]
      }}</span>
      <label class="row" style="flex-direction: row"
        >任务
        <select v-model="task">
          <option :value="null">全部</option>
          <option v-for="t in taskIds" :key="t" :value="t">#{{ t }}</option>
        </select>
      </label>
      <input v-model="text" placeholder="搜索日志" />
      <label class="row" style="flex-direction: row"
        ><input v-model="follow" type="checkbox" />自动滚动</label
      >
      <button @click="events = []">清屏</button>
    </div>
  </div>
  <div ref="box" class="log" data-testid="log">
    <div v-for="e in shown" :key="e.seq" :class="eventLevel(e)">{{ formatEvent(e) }}</div>
    <div v-if="!shown.length" class="muted">暂无日志</div>
  </div>
</template>
