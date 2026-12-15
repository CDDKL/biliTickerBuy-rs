<script setup lang="ts">
import UApp from "@nuxt/ui/components/App.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UTabs from "@nuxt/ui/components/Tabs.vue";
import { computed } from "vue";
import { useRoute, useRouter } from "vue-router";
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

/** Tab metadata in the shape expected by UTabs (without internal view components). */
const tabItems = computed(() => tabs.map(({ id, label, icon }) => ({ label, value: id, icon })));

/** Tab definition for the active route; KeepAlive caches its component without keeping hidden form fields in the DOM. */
const activeTab = computed(() => tabs.find((tab) => tab.id === current.value) ?? tabs[0]);

/** Maps the active theme to a matching Lucide icon. */
const themeIcon = computed(() => (theme.mode.value === "dark" ? "i-lucide-moon" : "i-lucide-sun"));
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
            :ui="{
              list: 'flex-wrap',
              indicator: 'hidden',
              trigger:
                'px-2.5 py-1.5 data-[state=active]:after:absolute data-[state=active]:after:inset-x-0 data-[state=active]:after:bottom-0 data-[state=active]:after:h-0.5 data-[state=active]:after:rounded-full data-[state=active]:after:bg-primary data-[state=active]:after:content-[\'\']',
            }"
          />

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
        </div>
      </header>

      <main class="mx-auto max-w-6xl px-4 py-6">
        <section role="tabpanel" :data-tab="current">
          <KeepAlive>
            <component :is="activeTab.comp" :key="activeTab.id" />
          </KeepAlive>
        </section>
      </main>
    </div>
  </UApp>
</template>
