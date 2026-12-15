<script setup lang="ts">
import UAlert from "@nuxt/ui/components/Alert.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import USelect from "@nuxt/ui/components/Select.vue";
import { ref } from "vue";
import { api, type ReleaseInfo } from "../lib/api.ts";
import { useAction, useNotify } from "../lib/feedback.ts";
import { waitForServerRestart } from "../lib/updateRestart.ts";

const notify = useNotify();
const checkAction = useAction();
const applyAction = useAction();
const channel = ref<"stable" | "prerelease">("stable");
const channelItems = [
  { label: "正式版", value: "stable" },
  { label: "预发布", value: "prerelease" },
];
const current = ref("");
const update = ref<ReleaseInfo | null | undefined>(undefined);

/** Checks the selected release channel for a newer build. */
const check = () =>
  checkAction.run(async () => {
    const r = await api.update(channel.value);
    current.value = r.current;
    update.value = r.update;
    notify.success(r.update ? `发现新版本 ${r.update.tag_name}` : `已是最新版本（${r.current}）`);
  });

/** Downloads and installs the available update, waiting for the restart to finish. */
const applyUpdate = () => {
  if (!update.value || applyAction.loading) return;
  return applyAction.run(async () => {
    const r = await api.applyUpdate(channel.value);
    if (r.restarting) {
      const back = await waitForServerRestart(() => api.health(), r.version, r.tag_name);
      if (back) {
        window.location.reload();
        return;
      }
      throw new Error("服务重启时间较长，请稍后手动刷新页面。");
    }
    notify.success(r.message || `已更新到 ${r.tag_name}`);
  });
};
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
        <USelect
          v-model="channel"
          :items="channelItems"
          class="w-40"
          :disabled="applyAction.loading || checkAction.loading"
        />
      </UFormField>
      <UButton
        :color="checkAction.success ? 'success' : 'primary'"
        :icon="
          checkAction.loading
            ? undefined
            : checkAction.success
              ? 'i-lucide-circle-check'
              : 'i-lucide-refresh-cw'
        "
        :loading="checkAction.loading"
        :disabled="applyAction.loading || checkAction.loading || checkAction.success"
        :label="checkAction.loading ? '检查中...' : checkAction.success ? '已检查' : '检查'"
        data-testid="check-update"
        @click="check"
      />
    </div>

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
          :color="applyAction.success ? 'success' : 'primary'"
          :icon="
            applyAction.loading
              ? undefined
              : applyAction.success
                ? 'i-lucide-circle-check'
                : 'i-lucide-download'
          "
          :label="applyAction.loading ? '更新中...' : applyAction.success ? '已更新' : '立即更新'"
          :loading="applyAction.loading"
          :disabled="checkAction.loading || applyAction.loading || applyAction.success"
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
