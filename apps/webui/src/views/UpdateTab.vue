<script setup lang="ts">
import UAlert from "@nuxt/ui/components/Alert.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import USelect from "@nuxt/ui/components/Select.vue";
import { ref } from "vue";
import { api, type ReleaseInfo } from "../lib/api.ts";
import { waitForServerRestart } from "../lib/updateRestart.ts";

const channel = ref<"stable" | "prerelease">("stable");
const channelItems = [
  { label: "正式版", value: "stable" },
  { label: "预发布", value: "prerelease" },
];
const current = ref("");
const update = ref<ReleaseInfo | null | undefined>(undefined);
const err = ref("");
const busy = ref(false);
const applying = ref(false);
const applyError = ref("");
const applyMessage = ref("");

/** Checks the selected release channel for a newer build. */
async function check() {
  err.value = "";
  applyError.value = "";
  applyMessage.value = "";
  busy.value = true;
  try {
    const r = await api.update(channel.value);
    current.value = r.current;
    update.value = r.update;
  } catch (e) {
    err.value = e instanceof Error ? e.message : String(e);
  } finally {
    busy.value = false;
  }
}

/** Downloads and installs the available update, waiting for the restart to finish. */
async function applyUpdate() {
  if (!update.value || applying.value) return;
  applyError.value = "";
  applyMessage.value = "";
  applying.value = true;
  try {
    const r = await api.applyUpdate(channel.value);
    applyMessage.value = r.message;
    if (r.restarting) {
      const back = await waitForServerRestart(() => api.health(), r.version, r.tag_name);
      if (back) {
        window.location.reload();
        return;
      }
      applyError.value = "服务重启时间较长，请稍后手动刷新页面。";
    }
  } catch (e) {
    applyError.value = e instanceof Error ? e.message : String(e);
  } finally {
    applying.value = false;
  }
}
</script>

<template>
  <UCard :ui="{ body: 'p-4 sm:p-5' }">
    <template #header>
      <div class="flex items-center gap-2">
        <UIcon name="i-lucide-refresh-cw" class="size-4.5 text-primary" />
        <h3 class="text-base font-semibold">检查更新</h3>
      </div>
    </template>

    <div class="flex flex-wrap items-end gap-3">
      <UFormField label="更新通道">
        <USelect v-model="channel" :items="channelItems" class="w-40" :disabled="applying" />
      </UFormField>
      <UButton
        color="primary"
        icon="i-lucide-refresh-cw"
        :loading="busy"
        :disabled="applying"
        label="检查"
        data-testid="check-update"
        @click="check"
      />
    </div>

    <UAlert
      v-if="err"
      class="mt-4"
      color="error"
      variant="soft"
      icon="i-lucide-circle-alert"
      :title="err"
      role="alert"
    />

    <div
      v-if="update"
      data-testid="update-result"
      class="mt-4 space-y-3 rounded-xl border border-default bg-elevated/40 p-4"
    >
      <p class="flex flex-wrap items-center gap-2 text-sm">
        <UIcon name="i-lucide-party-popper" class="size-4 text-primary" />
        发现新版本 <strong class="text-highlighted">{{ update.tag_name }}</strong
        >（当前 {{ current }}）
      </p>
      <div class="flex flex-wrap items-center gap-2">
        <UButton
          color="primary"
          icon="i-lucide-download"
          label="立即更新"
          :loading="applying"
          :disabled="busy || applying"
          data-testid="apply-update"
          @click="applyUpdate"
        />
        <UButton
          :to="update.html_url"
          external
          target="_blank"
          color="primary"
          variant="link"
          size="sm"
          trailing-icon="i-lucide-external-link"
        >
          查看发布页
        </UButton>
      </div>
      <p class="text-xs text-muted">
        自动下载并替换当前安装目录中的程序文件，保留配置、登录与任务数据；更新完成后服务会自动重启。
      </p>
      <UAlert
        v-if="applying"
        color="primary"
        variant="soft"
        icon="i-lucide-loader-circle"
        :title="applyMessage || '正在下载并替换程序文件，完成后服务会自动重启…'"
        data-testid="apply-update-progress"
      />
      <UAlert
        v-else-if="applyError"
        color="error"
        variant="soft"
        icon="i-lucide-circle-alert"
        :title="applyError"
        role="alert"
        data-testid="apply-update-error"
      />
      <UAlert
        v-else-if="applyMessage"
        color="success"
        variant="soft"
        icon="i-lucide-circle-check"
        :title="applyMessage"
        data-testid="apply-update-message"
      />
      <pre
        class="log-panel max-h-64 overflow-auto whitespace-pre-wrap rounded-lg border border-default bg-default p-3 text-muted"
        >{{ update.body }}</pre>
      <div v-if="update.assets.length" class="space-y-1.5">
        <p class="text-xs font-medium text-muted">下载资源</p>
        <div class="flex flex-col items-start gap-1.5">
          <UButton
            v-for="a in update.assets"
            :key="a.name"
            :to="a.browser_download_url"
            external
            target="_blank"
            color="neutral"
            variant="soft"
            size="xs"
            icon="i-lucide-download"
          >
            {{ a.name }}
          </UButton>
        </div>
      </div>
    </div>
    <UAlert
      v-else-if="update === null"
      class="mt-4"
      color="success"
      variant="soft"
      icon="i-lucide-circle-check"
      :title="`已是最新版本（${current}）`"
      data-testid="update-result"
    />
  </UCard>
</template>
