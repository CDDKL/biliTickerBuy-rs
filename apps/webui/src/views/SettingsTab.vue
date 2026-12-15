<script setup lang="ts">
import UAlert from "@nuxt/ui/components/Alert.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import { onMounted, ref } from "vue";
import { api } from "../lib/api.ts";
import { useAction, useNotify } from "../lib/feedback.ts";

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
const notify = useNotify();
const saveAction = useAction();
const testAction = useAction();
const form = ref<Record<string, any>>({});
const results = ref<{ name: string; ok: boolean }[] | null>(null);

/** Loads push settings from the server and reports failures through a toast. */
async function load() {
  try {
    form.value = await api.settings();
  } catch (e) {
    notify.error(e);
  }
}

/** Persists push settings and reports success through the button state and toast. */
const save = () =>
  saveAction.run(async () => {
    form.value = await api.saveSettings(form.value);
    notify.success("已保存");
  });

/** Saves current settings then tests each configured push channel. */
const test = () =>
  testAction.run(async () => {
    await api.saveSettings(form.value);
    const next = await api.notifyTest();
    results.value = next;
    if (!next.length) {
      notify.success("未配置任何推送渠道");
      return;
    }
    if (next.some((r) => !r.ok)) throw new Error("部分推送渠道测试失败");
    notify.success("推送测试通过");
  });

onMounted(() => void load());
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
        :color="saveAction.success ? 'success' : 'primary'"
        :icon="
          saveAction.loading
            ? undefined
            : saveAction.success
              ? 'i-lucide-circle-check'
              : 'i-lucide-save'
        "
        :label="saveAction.loading ? '保存中...' : saveAction.success ? '已保存' : '保存'"
        :loading="saveAction.loading"
        :disabled="saveAction.loading || saveAction.success"
        data-testid="save-settings"
        @click="save"
      />
      <UButton
        :color="testAction.success ? 'success' : 'neutral'"
        :variant="testAction.success ? 'soft' : 'outline'"
        :icon="
          testAction.loading
            ? undefined
            : testAction.success
              ? 'i-lucide-circle-check'
              : 'i-lucide-send'
        "
        :label="testAction.loading ? '测试中...' : testAction.success ? '测试成功' : '测试推送'"
        :loading="testAction.loading"
        :disabled="testAction.loading || testAction.success"
        data-testid="test-notify"
        @click="test"
      />
    </div>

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
