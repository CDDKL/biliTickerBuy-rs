<script setup lang="ts">
import UApp from "@nuxt/ui/components/App.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UContainer from "@nuxt/ui/components/Container.vue";
import UHeader from "@nuxt/ui/components/Header.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UMain from "@nuxt/ui/components/Main.vue";
import { computed } from "vue";
import { useRoute, useRouter } from "vue-router";
import HeaderTabs from "./components/HeaderTabs.vue";
import { resolveTabId, tabs, type TabId } from "./router.ts";
import { useTheme } from "./lib/theme.ts";

const route = useRoute();
const router = useRouter();
const theme = useTheme();

/** Active tab id derived from the current route. */
const current = computed<TabId>({
  get: () => resolveTabId(route.meta.tab),
  set: (id) => {
    if (route.name === id) return;
    void router.push({ name: id });
  },
});

/** Tab definition for the active route; KeepAlive caches its component without keeping hidden form fields in the DOM. */
const activeTab = computed(() => tabs.find((tab) => tab.id === current.value) ?? tabs[0]);

/** Maps the active theme to a matching Lucide icon. */
const themeIcon = computed(() => (theme.mode.value === "dark" ? "i-lucide-moon" : "i-lucide-sun"));
</script>

<template>
  <UApp :toaster="{ position: 'top-center', duration: 3000 }">
    <div class="min-h-screen bg-default text-default">
      <UHeader
        title="biliTickerBuy"
        :toggle="false"
        :ui="{
          root: 'z-30 bg-default/85 backdrop-blur supports-[backdrop-filter]:bg-default/70',
          container: 'max-w-6xl gap-x-4 sm:gap-x-5',
          left: 'flex shrink-0 items-center lg:flex-none',
          center: 'flex min-w-0 flex-1',
          right: 'flex shrink-0 items-center justify-end gap-1.5 lg:flex-none',
        }"
      >
        <template #left>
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
        </template>

        <HeaderTabs v-model="current" />

        <template #right>
          <UButton
            data-testid="theme-toggle"
            color="neutral"
            variant="subtle"
            size="sm"
            square
            :icon="themeIcon"
            :aria-label="`切换主题（当前：${theme.label.value}）`"
            :title="`主题：${theme.label.value}`"
            @click="theme.toggle()"
          />
        </template>
      </UHeader>

      <UMain>
        <UContainer class="max-w-6xl py-6">
          <section role="tabpanel" :data-tab="current">
            <KeepAlive>
              <component :is="activeTab.comp" :key="activeTab.id" />
            </KeepAlive>
          </section>
        </UContainer>
      </UMain>
    </div>
  </UApp>
</template>
