<script setup lang="ts">
import UAlert from "@nuxt/ui/components/Alert.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import { onMounted, ref } from "vue";
import { api } from "../lib/api.ts";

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
const form = ref<Record<string, any>>({});
const msg = ref("");
const err = ref("");
const results = ref<{ name: string; ok: boolean }[] | null>(null);

/** Runs a settings action with shared status/error clearing and error capture. */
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
  <UCard :ui="{ body: 'p-4 sm:p-5' }">
    <template #header>
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-bell-ring" class="size-4.5 text-primary" />
        <h3 class="text-base font-semibold">推送设置</h3>
      </div>
    </template>

    <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
      <UFormField v-for="f in FIELDS" :key="f.key" :label="f.label">
        <UInput
          v-if="f.type === 'number'"
          v-model="form[f.key]"
          type="number"
          step="any"
          class="w-full"
          :data-testid="`setting-${f.key}`"
        />
        <UInput
          v-else
          v-model="form[f.key]"
          :type="f.type ?? 'text'"
          :icon="f.type === 'password' ? 'i-lucide-lock-keyhole' : 'i-lucide-settings-2'"
          autocomplete="off"
          class="w-full"
          :data-testid="`setting-${f.key}`"
        />
      </UFormField>
    </div>

    <div class="mt-4 flex flex-wrap items-center gap-2">
      <UButton
        color="primary"
        icon="i-lucide-save"
        label="保存"
        data-testid="save-settings"
        @click="save"
      />
      <UButton
        color="neutral"
        variant="outline"
        icon="i-lucide-send"
        label="测试推送"
        @click="test"
      />
    </div>

    <UAlert
      v-if="msg"
      class="mt-3"
      color="success"
      variant="soft"
      icon="i-lucide-circle-check"
      :title="msg"
      role="status"
    />
    <UAlert
      v-if="err"
      class="mt-3"
      color="error"
      variant="soft"
      icon="i-lucide-circle-alert"
      :title="err"
      role="alert"
    />

    <div v-if="results" class="mt-4 space-y-2">
      <UAlert
        v-for="r in results"
        :key="r.name"
        :color="r.ok ? 'success' : 'error'"
        variant="soft"
        :icon="r.ok ? 'i-lucide-circle-check' : 'i-lucide-circle-x'"
        :title="`${r.name}：${r.ok ? '成功' : '失败'}`"
      />
      <UAlert
        v-if="!results.length"
        color="neutral"
        variant="soft"
        icon="i-lucide-info"
        title="未配置任何推送渠道"
      />
    </div>
  </UCard>
</template>
