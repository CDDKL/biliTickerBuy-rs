<script setup lang="ts">
import { onMounted, ref } from "vue";
import { api, type NotifySettings } from "../lib/api.ts";

const FIELDS: { key: string; label: string; type?: "number" | "password" }[] = [
  { key: "serverchanKey", label: "Server酱 SendKey", type: "password" },
  { key: "serverchan3ApiUrl", label: "Server酱³ API URL" },
  { key: "pushplusToken", label: "PushPlus Token", type: "password" },
  { key: "barkToken", label: "Bark Token", type: "password" },
  { key: "ntfyUrl", label: "Ntfy URL" },
  { key: "ntfyUsername", label: "Ntfy 用户名" },
  { key: "ntfyPassword", label: "Ntfy 密码", type: "password" },
  { key: "meowNickname", label: "MeoW 昵称" },
  { key: "telegramBotToken", label: "Telegram Bot Token", type: "password" },
  { key: "telegramChatId", label: "Telegram Chat ID" },
  { key: "notifyConnectTimeout", label: "连接超时（秒）", type: "number" },
  { key: "notifyReadTimeout", label: "读取超时（秒）", type: "number" },
  { key: "notifyRetries", label: "重试次数", type: "number" },
  { key: "notifyBackoff", label: "重试退避（秒）", type: "number" },
];
const form = ref<NotifySettings>({});
const msg = ref("");
const err = ref("");
const results = ref<{ name: string; ok: boolean }[] | null>(null);

async function run(fn: () => Promise<void>) {
  msg.value = err.value = "";
  try {
    await fn();
  } catch (e) {
    err.value = e instanceof Error ? e.message : String(e);
  }
}
const load = () => run(async () => void (form.value = await api.settings()));
const save = () =>
  run(async () => void ((form.value = await api.saveSettings(form.value)), (msg.value = "已保存")));
const test = () =>
  run(
    async () => void (await api.saveSettings(form.value), (results.value = await api.notifyTest())),
  );
onMounted(load);
</script>

<template>
  <div class="card">
    <h3>推送设置</h3>
    <div class="grid">
      <label v-for="f in FIELDS" :key="f.key"
        >{{ f.label }}
        <input
          v-if="f.type === 'number'"
          v-model.number="form[f.key]"
          type="number"
          step="any"
          :data-testid="`setting-${f.key}`"
        />
        <input
          v-else
          v-model="form[f.key]"
          :type="f.type ?? 'text'"
          autocomplete="off"
          :data-testid="`setting-${f.key}`"
        />
      </label>
    </div>
    <div class="row" style="margin-top: 12px">
      <button class="primary" data-testid="save-settings" @click="save">保存</button>
      <button @click="test">测试推送</button>
      <span v-if="msg" class="ok" role="status">{{ msg }}</span>
      <span v-if="err" class="error" role="alert">{{ err }}</span>
    </div>
    <ul v-if="results">
      <li v-for="r in results" :key="r.name" :class="r.ok ? 'ok' : 'error'">
        {{ r.name }}：{{ r.ok ? "成功" : "失败" }}
      </li>
      <li v-if="!results.length" class="muted">未配置任何推送渠道</li>
    </ul>
  </div>
</template>
