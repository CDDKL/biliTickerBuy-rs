<script setup lang="ts">
import UApp from "@nuxt/ui/components/App.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UTabs from "@nuxt/ui/components/Tabs.vue";
import { computed, ref } from "vue";
import { useTheme } from "./lib/theme.ts";
import LogTab from "./views/LogTab.vue";
import ProblemsTab from "./views/ProblemsTab.vue";
import ProxyTab from "./views/ProxyTab.vue";
import SettingsTab from "./views/SettingsTab.vue";
import TasksTab from "./views/TasksTab.vue";
import UpdateTab from "./views/UpdateTab.vue";

const tabs = [
  { id: "tasks", label: "抢票任务", icon: "i-lucide-list-checks", comp: TasksTab },
  { id: "log", label: "日志", icon: "i-lucide-scroll-text", comp: LogTab },
  { id: "proxy", label: "代理设置", icon: "i-lucide-network", comp: ProxyTab },
  { id: "settings", label: "推送设置", icon: "i-lucide-bell-ring", comp: SettingsTab },
  { id: "update", label: "检查更新", icon: "i-lucide-refresh-cw", comp: UpdateTab },
  { id: "problems", label: "常见问题", icon: "i-lucide-circle-help", comp: ProblemsTab },
] as const;
const current = ref<(typeof tabs)[number]["id"]>("tasks");
const theme = useTheme();

/** Tab metadata in the shape expected by UTabs (without internal view components). */
const tabItems = computed(() => tabs.map(({ id, label, icon }) => ({ label, value: id, icon })));

/** Maps the current theme label to a matching Lucide icon. */
const themeIcon = computed(
  () =>
    ({
      跟随系统: "i-lucide-monitor",
      深色: "i-lucide-moon",
      浅色: "i-lucide-sun",
    })[theme.label.value] ?? "i-lucide-sun",
);
</script>

<template>
  <UApp>
    <div class="min-h-screen bg-default text-default">
      <header
        class="sticky top-0 z-30 border-b border-default bg-default/85 backdrop-blur supports-[backdrop-filter]:bg-default/70"
      >
        <div class="mx-auto flex max-w-6xl flex-wrap items-center gap-x-5 gap-y-3 px-4 py-3">
          <div class="flex items-center gap-2.5">
            <span
              class="flex size-9 items-center justify-center rounded-xl bg-primary/15 text-primary ring-1 ring-primary/25"
            >
              <UIcon name="i-lucide-ticket" class="size-5" />
            </span>
            <div class="leading-tight">
              <strong class="block text-base font-semibold tracking-tight">biliTickerBuy</strong>
              <span class="hidden text-xs text-muted sm:block">B 站抢票控制台</span>
            </div>
          </div>

          <UTabs
            v-model="current"
            :items="tabItems"
            :content="false"
            variant="link"
            color="primary"
            class="min-w-0 flex-1"
            :ui="{ list: 'flex-wrap', trigger: 'px-2.5 py-1.5' }"
          />

          <UButton
            data-testid="theme-toggle"
            color="neutral"
            variant="subtle"
            size="sm"
            :icon="themeIcon"
            :label="`主题：${theme.label.value}`"
            :title="`主题：${theme.label.value}`"
            @click="theme.next()"
          />
        </div>
      </header>

      <main class="mx-auto max-w-6xl px-4 py-6">
        <template v-for="t in tabs" :key="t.id">
          <section v-show="current === t.id" role="tabpanel" :data-tab="t.id">
            <component :is="t.comp" />
          </section>
        </template>
      </main>
    </div>
  </UApp>
</template>
