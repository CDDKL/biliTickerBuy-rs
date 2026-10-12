<script setup lang="ts">
import { useIntervalFn } from "@vueuse/core";
import { computed, onMounted, ref } from "vue";
import { api, type SavedConfig, type TaskInfo } from "../lib/api.ts";
import { STATUS_TEXT, beijingNow, validateStartTime } from "../lib/format.ts";
import QrImage from "./QrImage.vue";

const configs = ref<SavedConfig[]>([]);
const selected = ref<string[]>([]);
const timeStart = ref("");
const intervalMs = ref(300);
const retryLimit = ref(20);
const notify = ref(true);
const prearm = ref(true);
const tasks = ref<TaskInfo[]>([]);
const time = ref<{ timeoffset: number; source: string } | null>(null);
const error = ref("");

const timeError = computed(() => validateStartTime(timeStart.value));
async function guard(fn: () => Promise<void>) {
  error.value = "";
  try {
    await fn();
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e);
  }
}
const refresh = () =>
  guard(async () => {
    [configs.value, tasks.value, time.value] = await Promise.all([
      api.configs(),
      api.tasks(),
      api.time(),
    ]);
  });
const start = () =>
  guard(async () => {
    await api.startTasks({
      configs: selected.value,
      time_start: timeStart.value.trim(),
      interval_ms: intervalMs.value,
      retry_limit: retryLimit.value,
      notify: notify.value,
      prearm: prearm.value,
    });
    tasks.value = await api.tasks();
  });
const stop = (id: number) => guard(async () => void (await api.stopTask(id)));
const removeConfig = (name: string) =>
  guard(async () => {
    await api.deleteConfig(name);
    selected.value = selected.value.filter((n) => n !== name);
    configs.value = await api.configs();
  });
const sync = () => guard(async () => void (time.value = await api.syncTime()));
const anyRunning = computed(() => tasks.value.some((t) => t.status === "running"));
useIntervalFn(async () => {
  if (anyRunning.value) tasks.value = await api.tasks().catch(() => tasks.value);
}, 1000);
onMounted(refresh);
</script>

<template>
  <p v-if="error" class="error" role="alert">{{ error }}</p>
  <div class="card">
    <h3>选择配置</h3>
    <div class="row"><button @click="refresh">刷新列表</button></div>
    <table v-if="configs.length">
      <thead>
        <tr>
          <th></th>
          <th>配置</th>
          <th>账号</th>
          <th>起售</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="c in configs" :key="c.name">
          <td><input v-model="selected" type="checkbox" :value="c.name" :aria-label="c.name" /></td>
          <td>
            {{ c.detail ?? c.name }}
            <div class="muted">{{ c.identity }}</div>
          </td>
          <td>{{ c.username }}</td>
          <td>{{ c.sale_start }}</td>
          <td><button @click="removeConfig(c.name)">删除</button></td>
        </tr>
      </tbody>
    </table>
    <p v-else class="muted">还没有配置，请先在「生成配置」页生成。</p>
  </div>
  <div class="card">
    <h3>抢票参数</h3>
    <div class="grid">
      <label
        >开始时间（北京时间，留空立即开始）
        <input v-model="timeStart" data-testid="time-start" placeholder="2026-10-01 12:00:00" />
        <span v-if="timeError" class="error">{{ timeError }}</span>
      </label>
      <label>请求间隔（毫秒）<input v-model.number="intervalMs" type="number" min="1" /></label>
      <label>单轮重试次数<input v-model.number="retryLimit" type="number" min="1" /></label>
    </div>
    <div class="row" style="margin-top: 12px">
      <button @click="timeStart = beijingNow(10)">10 秒后</button>
      <label class="row" style="flex-direction: row"
        ><input v-model="prearm" type="checkbox" />开抢前预热（登录/项目/连接/校时）</label
      >
      <label class="row" style="flex-direction: row"
        ><input v-model="notify" type="checkbox" />成功后推送</label
      >
    </div>
    <p class="muted" v-if="time">
      时间源：{{ time.source }}，偏移 {{ time.timeoffset.toFixed(3) }}s
      <button @click="sync">校时</button>
    </p>
    <button
      class="primary"
      data-testid="start"
      :disabled="!selected.length || !!timeError"
      @click="start"
    >
      开始抢票
    </button>
  </div>
  <div class="card" v-if="tasks.length">
    <h3>任务</h3>
    <table data-testid="tasks">
      <thead>
        <tr>
          <th>#</th>
          <th>配置</th>
          <th>状态</th>
          <th>结果</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="t in tasks" :key="t.id">
          <td>{{ t.id }}</td>
          <td>{{ t.name }}</td>
          <td
            :data-status="t.status"
            :class="{ ok: t.status === 'success', error: t.status === 'failed' }"
          >
            {{ STATUS_TEXT[t.status] ?? t.status }}
          </td>
          <td>
            {{ t.result?.message ?? "" }}
            <div v-if="t.result?.payment?.payment_code_url">
              <QrImage :text="t.result.payment.payment_code_url" label="支付二维码" />
              <div class="muted">请尽快扫码支付</div>
            </div>
            <a
              v-else-if="t.result?.payment?.payment_url"
              :href="t.result.payment.payment_url"
              target="_blank"
              rel="noopener"
              >前往支付</a
            >
          </td>
          <td><button v-if="t.status === 'running'" @click="stop(t.id)">停止</button></td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
