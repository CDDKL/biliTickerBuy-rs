<script setup lang="ts">
import UAlert from "@nuxt/ui/components/Alert.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UCheckbox from "@nuxt/ui/components/Checkbox.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import USelect from "@nuxt/ui/components/Select.vue";
import UTextarea from "@nuxt/ui/components/Textarea.vue";
import { computed, onMounted, ref } from "vue";
import { api } from "../lib/api.ts";
import { useAction, useNotify } from "../lib/feedback.ts";
import { buildProxySettingsWarnings } from "../lib/taskWarnings.ts";

const notify = useNotify();
const proxySaveAction = useAction();
const proxyClearAction = useAction();
const proxyTestAction = useAction();
const apiSaveAction = useAction();
const fetchAction = useAction();
const strategySaveAction = useAction();
const form = ref<Record<string, any>>({});
const proxyText = ref("");
const timeout = ref(10);
const testOutput = ref("");

const protocolItems = [
  { label: "自动识别（推荐）", value: "auto" },
  { label: "HTTP", value: "http" },
  { label: "SOCKS5", value: "socks5" },
];
const strategyItems = [
  { label: "均匀分配", value: "balanced" },
  { label: "队列模式", value: "queue" },
  { label: "代理池并发", value: "local_fanout" },
];

/** Splits multiline/comma-separated proxy text into trimmed non-empty entries. */
function splitProxyLines(text: unknown): string[] {
  return String(text ?? "")
    .split(/[\n,]+/)
    .map((item) => item.trim())
    .filter(Boolean);
}

/** Serializes proxy text to the comma-separated persisted representation. */
function normalizeProxyText(text: unknown): string {
  return splitProxyLines(text).join(",");
}

/** Formats comma-separated proxy text as one proxy per line for display. */
function proxyDisplayText(text: unknown): string {
  return splitProxyLines(text).join("\n");
}

/** Builds the settings payload with a valid Clash port cap for persistence. */
function settingsPayload(): Record<string, any> {
  const payload = { ...form.value };
  const maxPorts = Math.trunc(Number(payload.clashProxyMaxPorts));
  payload.clashProxyMaxPorts = Number.isFinite(maxPorts) ? Math.min(64, Math.max(1, maxPorts)) : 3;
  return payload;
}

/** Computes advisory warnings for direct connections and shared proxy exits. */
const settingsWarnings = computed(() => buildProxySettingsWarnings(form.value));

/** Loads proxy settings from the server and reports failures through a toast. */
async function load() {
  try {
    form.value = await api.settings();
    proxyText.value = proxyDisplayText(form.value.https_proxy);
  } catch (e) {
    notify.error(e);
  }
}

/** Persists the proxy server list and updates the form state. */
const saveProxy = () =>
  proxySaveAction.run(async () => {
    form.value = await api.saveSettings({
      ...settingsPayload(),
      https_proxy: normalizeProxyText(proxyText.value),
    });
    proxyText.value = proxyDisplayText(form.value.https_proxy);
    notify.success("代理配置已保存");
  });

/** Clears the saved proxy server list. */
const clearProxy = () =>
  proxyClearAction.run(async () => {
    form.value = await api.saveSettings({ ...settingsPayload(), https_proxy: "" });
    proxyText.value = "";
    testOutput.value = "";
    notify.success("代理配置已清空");
  });

/** Persists proxy API settings. */
const saveApi = () =>
  apiSaveAction.run(async () => {
    form.value = await api.saveSettings(settingsPayload());
    notify.success("代理 API 配置已保存");
  });

/** Tests connectivity for the configured proxies and displays the report. */
const testProxy = () =>
  proxyTestAction.run(async () => {
    testOutput.value = "";
    const proxies = normalizeProxyText(proxyText.value) || "none";
    const r = await api.proxyTest(proxies, timeout.value);
    testOutput.value = r.output || r.result || r.text || JSON.stringify(r.results);
    notify.success("代理测试完成");
  });

/** Fetches proxies from the configured provider API and fills the proxy list. */
const fetchFromApi = () =>
  fetchAction.run(async () => {
    const r = await api.proxyFetch(
      String(form.value.proxyApiUrl ?? ""),
      String(form.value.proxyApiProtocol ?? "auto"),
    );
    form.value.https_proxy = r.proxy_string;
    proxyText.value = proxyDisplayText(r.proxy_string);
    notify.success(r.message || r.result || `已获取 ${r.count} 个代理`);
  });

/** Persists proxy assignment and policy settings. */
const saveStrategy = () =>
  strategySaveAction.run(async () => {
    form.value = await api.saveSettings(settingsPayload());
    notify.success("代理策略已保存");
  });

onMounted(() => void load());
</script>

<template>
  <div class="space-y-4">
    <UCard :ui="{ body: 'p-4 sm:p-5' }">
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-server" class="size-4.5 text-primary" />
          <h3 class="text-base font-semibold">填写你的代理服务器</h3>
        </div>
      </template>

      <UFormField label="代理服务器地址">
        <UTextarea
          v-model="proxyText"
          :rows="4"
          class="w-full"
          data-testid="setting-https_proxy"
          placeholder="每行填写一个代理地址，留空表示只使用直连&#10;例如：&#10;http://127.0.0.1:8080&#10;socks5://127.0.0.1:1080"
        />
      </UFormField>
      <div class="mt-3 flex flex-wrap gap-2">
        <UButton
          :color="proxySaveAction.success ? 'success' : 'primary'"
          :icon="
            proxySaveAction.loading
              ? undefined
              : proxySaveAction.success
                ? 'i-lucide-circle-check'
                : 'i-lucide-save'
          "
          :label="
            proxySaveAction.loading
              ? '保存中...'
              : proxySaveAction.success
                ? '已保存'
                : '保存代理配置'
          "
          :loading="proxySaveAction.loading"
          :disabled="proxySaveAction.loading || proxySaveAction.success"
          data-testid="save-proxy"
          @click="saveProxy"
        />
        <UButton
          :color="proxyClearAction.success ? 'success' : 'neutral'"
          :variant="proxyClearAction.success ? 'soft' : 'outline'"
          :icon="
            proxyClearAction.loading
              ? undefined
              : proxyClearAction.success
                ? 'i-lucide-circle-check'
                : 'i-lucide-eraser'
          "
          :label="
            proxyClearAction.loading
              ? '清空中...'
              : proxyClearAction.success
                ? '已清空'
                : '清空代理配置'
          "
          :loading="proxyClearAction.loading"
          :disabled="proxyClearAction.loading || proxyClearAction.success"
          data-testid="clear-proxy"
          @click="clearProxy"
        />
        <UButton
          :color="proxyTestAction.success ? 'success' : 'neutral'"
          :variant="proxyTestAction.success ? 'solid' : 'soft'"
          :icon="
            proxyTestAction.loading
              ? undefined
              : proxyTestAction.success
                ? 'i-lucide-circle-check'
                : 'i-lucide-activity'
          "
          :loading="proxyTestAction.loading"
          :disabled="proxyTestAction.loading || proxyTestAction.success"
          data-testid="test-proxy"
          @click="testProxy"
        >
          {{
            proxyTestAction.loading
              ? "测试中..."
              : proxyTestAction.success
                ? "测试完成"
                : "测试代理连通性"
          }}
        </UButton>
      </div>

      <UFormField label="测试代理超时时间（秒）" class="mt-4 max-w-xs">
        <UInput v-model="timeout" type="number" min="5" max="60" step="1" class="w-full" />
      </UFormField>

      <pre
        v-if="testOutput"
        class="mt-3 max-h-80 overflow-auto whitespace-pre-wrap rounded-xl border border-default bg-elevated/60 p-3 text-xs"
        data-testid="proxy-test-result"
        >{{ testOutput }}</pre>
      <p class="mt-3 text-xs leading-relaxed text-muted">
        支持
        <code class="rounded bg-elevated px-1 py-0.5 text-toned">http://</code>、<code
          class="rounded bg-elevated px-1 py-0.5 text-toned"
          >https://</code
        >、<code class="rounded bg-elevated px-1 py-0.5 text-toned">socks5://</code>
        格式；每个代理一行，也支持逗号分隔。留空表示只使用直连。
      </p>
    </UCard>

    <UCard :ui="{ body: 'p-4 sm:p-5' }">
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-cloud-download" class="size-4.5 text-primary" />
          <h3 class="text-base font-semibold">通过代理 API 获取</h3>
        </div>
      </template>

      <div class="grid gap-4 sm:grid-cols-2">
        <UFormField label="代理 API 地址">
          <UInput
            v-model="form.proxyApiUrl"
            icon="i-lucide-link"
            placeholder="粘贴代理服务商后台生成的提取 API 链接"
            data-testid="setting-proxyApiUrl"
            class="w-full"
          />
        </UFormField>
        <UFormField label="代理地址类型">
          <USelect
            v-model="form.proxyApiProtocol"
            :items="protocolItems"
            class="w-full"
            data-testid="setting-proxyApiProtocol"
          />
        </UFormField>
      </div>
      <div class="mt-3 flex flex-wrap gap-2">
        <UButton
          :color="apiSaveAction.success ? 'success' : 'neutral'"
          :variant="apiSaveAction.success ? 'soft' : 'outline'"
          :icon="
            apiSaveAction.loading
              ? undefined
              : apiSaveAction.success
                ? 'i-lucide-circle-check'
                : 'i-lucide-save'
          "
          :label="
            apiSaveAction.loading ? '保存中...' : apiSaveAction.success ? '已保存' : '保存 API 配置'
          "
          :loading="apiSaveAction.loading"
          :disabled="apiSaveAction.loading || apiSaveAction.success"
          data-testid="save-proxy-api"
          @click="saveApi"
        />
        <UButton
          :color="fetchAction.success ? 'success' : 'primary'"
          :variant="fetchAction.success ? 'solid' : 'soft'"
          :icon="
            fetchAction.loading
              ? undefined
              : fetchAction.success
                ? 'i-lucide-circle-check'
                : 'i-lucide-download'
          "
          :loading="fetchAction.loading"
          :disabled="fetchAction.loading || fetchAction.success"
          data-testid="fetch-proxy"
          @click="fetchFromApi"
        >
          {{
            fetchAction.loading ? "获取中..." : fetchAction.success ? "已获取" : "获取并填入代理"
          }}
        </UButton>
      </div>
    </UCard>

    <UCard :ui="{ body: 'p-4 sm:p-5' }">
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-shuffle" class="size-4.5 text-primary" />
          <h3 class="text-base font-semibold">代理策略</h3>
        </div>
      </template>

      <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        <UFormField label="任务代理分配策略">
          <USelect
            v-model="form.proxyAssignmentStrategy"
            :items="strategyItems"
            class="w-full"
            data-testid="setting-proxyAssignmentStrategy"
          />
        </UFormField>
        <div class="flex items-end pb-2">
          <UCheckbox
            v-model="form.proxyIncludeDirect"
            label="允许使用直连（none）"
            data-testid="setting-proxyIncludeDirect"
          />
        </div>
        <UFormField label="队列并发上限（仅队列模式）">
          <UInput
            v-model="form.queueConcurrencyLimit"
            type="number"
            min="0"
            step="1"
            class="w-full"
          />
        </UFormField>
        <UFormField label="Clash 代理端口上限（默认 3）">
          <UInput
            v-model="form.clashProxyMaxPorts"
            type="number"
            min="1"
            max="64"
            step="1"
            class="w-full"
            data-testid="setting-clashProxyMaxPorts"
          />
        </UFormField>
        <UFormField label="抢票并行数">
          <UInput
            v-model="form.h2ConnectionsPerSourceIp"
            type="number"
            min="1"
            step="1"
            class="w-full"
          />
        </UFormField>
        <UFormField label="单代理最大连续失败次数">
          <UInput
            v-model="form.proxyMaxConsecutiveFailures"
            type="number"
            min="1"
            step="1"
            class="w-full"
          />
        </UFormField>
        <UFormField label="代理冷却时间（秒）">
          <UInput
            v-model="form.proxyCooldownSeconds"
            type="number"
            min="1"
            step="1"
            class="w-full"
          />
        </UFormField>
        <UFormField label="风控后休眠上限（秒）">
          <UInput
            v-model="form.proxyBackoffMaxSeconds"
            type="number"
            min="1"
            step="1"
            class="w-full"
          />
        </UFormField>
      </div>

      <div class="mt-4 flex flex-wrap items-center gap-3">
        <UButton
          :color="strategySaveAction.success ? 'success' : 'primary'"
          :icon="
            strategySaveAction.loading
              ? undefined
              : strategySaveAction.success
                ? 'i-lucide-circle-check'
                : 'i-lucide-save'
          "
          :label="
            strategySaveAction.loading
              ? '保存中...'
              : strategySaveAction.success
                ? '已保存'
                : '保存代理策略'
          "
          :loading="strategySaveAction.loading"
          :disabled="strategySaveAction.loading || strategySaveAction.success"
          data-testid="save-proxy-strategy"
          @click="saveStrategy"
        />
      </div>
      <p class="mt-3 text-xs leading-relaxed text-muted">
        Clash 模式会按账号固定分配独立节点端口，最多使用上方端口上限（默认
        3，避免节点服务商限流）；账号数超过上限时，新账号会复用当前并发占用最少的端口，同时启动的任务优先保持不同端口。
      </p>
      <div
        v-if="settingsWarnings.length"
        class="mt-3 space-y-2"
        data-testid="proxy-settings-warnings"
      >
        <UAlert
          v-for="warning in settingsWarnings"
          :key="warning"
          color="warning"
          variant="soft"
          icon="i-lucide-triangle-alert"
          title="代理出口重叠风险"
          :description="warning"
          data-testid="proxy-exit-warning"
        />
      </div>
    </UCard>
  </div>
</template>
