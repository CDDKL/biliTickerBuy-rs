<script setup lang="ts">
import { ref } from "vue";
import { useTheme } from "./lib/theme.ts";
import ConfigTab from "./views/ConfigTab.vue";
import GoTab from "./views/GoTab.vue";
import LogTab from "./views/LogTab.vue";
import SettingsTab from "./views/SettingsTab.vue";
import UpdateTab from "./views/UpdateTab.vue";
import ProblemsTab from "./views/ProblemsTab.vue";

const tabs = [
  { id: "config", label: "生成配置", comp: ConfigTab },
  { id: "go", label: "操作抢票", comp: GoTab },
  { id: "log", label: "日志", comp: LogTab },
  { id: "settings", label: "推送设置", comp: SettingsTab },
  { id: "update", label: "检查更新", comp: UpdateTab },
  { id: "problems", label: "常见问题", comp: ProblemsTab },
] as const;
const current = ref<(typeof tabs)[number]["id"]>("config");
const theme = useTheme();
</script>

<template>
  <header class="top">
    <strong>biliTickerBuy</strong>
    <nav role="tablist">
      <button
        v-for="t in tabs"
        :key="t.id"
        role="tab"
        :aria-selected="current === t.id"
        :class="{ active: current === t.id }"
        @click="current = t.id"
      >
        {{ t.label }}
      </button>
    </nav>
    <button
      class="theme"
      data-testid="theme-toggle"
      :title="`主题：${theme.label.value}`"
      @click="theme.next()"
    >
      主题：{{ theme.label.value }}
    </button>
  </header>
  <main>
    <template v-for="t in tabs" :key="t.id">
      <section v-show="current === t.id" role="tabpanel" :data-tab="t.id">
        <component :is="t.comp" />
      </section>
    </template>
  </main>
</template>

<style scoped>
.top {
  display: flex;
  gap: 16px;
  align-items: center;
  padding: 12px 20px;
  border-bottom: 1px solid var(--border);
  background: var(--bg-surface);
  flex-wrap: wrap;
}
nav {
  display: flex;
  gap: 4px;
  flex: 1;
  flex-wrap: wrap;
}
nav button {
  border-color: transparent;
  background: transparent;
}
nav button.active {
  background: var(--bg-muted);
  border-color: var(--border);
  color: var(--accent);
}
main {
  max-width: 1100px;
  margin: 0 auto;
  padding: 20px;
}
</style>
