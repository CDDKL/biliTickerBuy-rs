<script setup lang="ts">
import UAlert from "@nuxt/ui/components/Alert.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UCard from "@nuxt/ui/components/Card.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import USelect from "@nuxt/ui/components/Select.vue";
import { ref } from "vue";
import { api, type ReleaseInfo } from "../lib/api.ts";

const channel = ref<"stable" | "prerelease">("stable");
const channelItems = [
  { label: "正式版", value: "stable" },
  { label: "预发布", value: "prerelease" },
];
const current = ref("");
const update = ref<ReleaseInfo | null | undefined>(undefined);
const err = ref("");
const busy = ref(false);

/** Checks the selected release channel for a newer build. */
async function check() {
  err.value = "";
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
        <USelect v-model="channel" :items="channelItems" class="w-40" />
      </UFormField>
      <UButton
        color="primary"
        icon="i-lucide-refresh-cw"
        :loading="busy"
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
