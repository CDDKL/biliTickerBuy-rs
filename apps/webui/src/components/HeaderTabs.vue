<script setup lang="ts">
import UButton from "@nuxt/ui/components/Button.vue";
import UDropdownMenu from "@nuxt/ui/components/DropdownMenu.vue";
import type { DropdownMenuItem } from "@nuxt/ui/components/DropdownMenu.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UTabs from "@nuxt/ui/components/Tabs.vue";
import { useResizeObserver } from "@vueuse/core";
import { computed, onMounted, ref } from "vue";
import { countVisibleTabs } from "../lib/tabOverflow.ts";
import { tabs, type TabId } from "../router.ts";

/** Active tab route value shared with the app shell. */
const activeTab = defineModel<TabId>({ required: true });

/** Horizontal padding inside the UTabs list (`p-1` on both sides), in pixels. */
const TAB_LIST_PADDING = 8;
/** Space between the visible tab strip and the overflow trigger (`ms-1`), in pixels. */
const OVERFLOW_GAP = 4;

const TAB_TRIGGER_CLASS =
  "shrink-0 whitespace-nowrap px-2.5 py-1.5 data-[state=active]:after:absolute data-[state=active]:after:inset-x-0 data-[state=active]:after:bottom-0 data-[state=active]:after:h-0.5 data-[state=active]:after:rounded-full data-[state=active]:after:bg-primary data-[state=active]:after:content-['']";

/** Shared content classes used to measure each tab trigger width before rendering. */
const TAB_MEASURE_CLASS =
  "inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap px-2.5 py-1.5 text-sm font-medium";

const containerRef = ref<HTMLElement | null>(null);
const measureRef = ref<HTMLElement | null>(null);
const overflowMeasureRef = ref<HTMLElement | null>(null);
const visibleCount = ref<number>(tabs.length);

/** Visible leading tabs rendered in the header tab strip. */
const visibleTabs = computed(() => tabs.slice(0, visibleCount.value));

/** Trailing tabs collapsed into the secondary overflow menu. */
const overflowTabs = computed(() => tabs.slice(visibleCount.value));

/** UTabs item metadata for the currently visible tabs. */
const visibleTabItems = computed(() =>
  visibleTabs.value.map(({ id, label, icon }) => ({ label, value: id, icon })),
);

/** Whether the active route lives inside the secondary overflow menu. */
const overflowActive = computed(() => overflowTabs.value.some((tab) => tab.id === activeTab.value));

/** Dropdown menu items for the collapsed tabs, marking the active one. */
const overflowMenuItems = computed<DropdownMenuItem[]>(() =>
  overflowTabs.value.map((tab) => {
    const active = tab.id === activeTab.value;
    return {
      label: tab.label,
      icon: tab.icon,
      active,
      color: active ? "primary" : undefined,
      onSelect: () => {
        activeTab.value = tab.id;
      },
    };
  }),
);

/**
 * Measures the available header space and tab triggers, then updates how many
 * leading tabs stay visible before the rest collapse into the overflow menu.
 */
function updateVisibleCount() {
  const container = containerRef.value;
  const measure = measureRef.value;
  if (!container || !measure) return;

  const availableWidth = container.getBoundingClientRect().width - TAB_LIST_PADDING;
  if (availableWidth <= 0) return;

  const tabWidths = Array.from(measure.children).map(
    (child) => child.getBoundingClientRect().width,
  );
  const overflowWidth = overflowMeasureRef.value?.getBoundingClientRect().width ?? 0;
  visibleCount.value = countVisibleTabs(tabWidths, availableWidth, overflowWidth, OVERFLOW_GAP);
}

useResizeObserver(containerRef, updateVisibleCount);
useResizeObserver(measureRef, updateVisibleCount);
useResizeObserver(overflowMeasureRef, updateVisibleCount);

onMounted(() => {
  updateVisibleCount();
  if (typeof document !== "undefined" && document.fonts) {
    void document.fonts.ready.then(updateVisibleCount);
  }
});
</script>

<template>
  <div
    ref="containerRef"
    class="relative flex min-w-0 flex-1 items-center"
    :class="visibleTabs.length === 0 ? 'justify-end' : ''"
  >
    <UTabs
      v-if="visibleTabs.length > 0"
      v-model="activeTab"
      :items="visibleTabItems"
      :content="false"
      variant="link"
      color="primary"
      class="min-w-0 flex-1"
      :ui="{
        list: 'flex-nowrap',
        indicator: 'hidden',
        trigger: TAB_TRIGGER_CLASS,
      }"
    />

    <UDropdownMenu
      v-if="overflowTabs.length > 0"
      :items="overflowMenuItems"
      :content="{ align: 'end', sideOffset: 8 }"
      :ui="{ content: 'min-w-40' }"
    >
      <UButton
        data-testid="tabs-overflow-menu"
        :color="overflowActive ? 'primary' : 'neutral'"
        :variant="overflowActive ? 'soft' : 'ghost'"
        size="sm"
        label="更多"
        trailing-icon="i-lucide-chevron-down"
        class="ms-1 shrink-0"
        :aria-label="overflowActive ? '更多标签页（当前标签在菜单中）' : '更多标签页'"
      />
    </UDropdownMenu>

    <span
      ref="measureRef"
      aria-hidden="true"
      class="pointer-events-none invisible absolute left-0 top-0 flex w-max"
    >
      <span v-for="tab in tabs" :key="tab.id" :class="TAB_MEASURE_CLASS">
        <UIcon :name="tab.icon" class="size-5 shrink-0" />
        <span>{{ tab.label }}</span>
      </span>
    </span>

    <span
      ref="overflowMeasureRef"
      aria-hidden="true"
      class="pointer-events-none invisible absolute left-0 top-0 w-max"
    >
      <UButton
        color="neutral"
        variant="ghost"
        size="sm"
        label="更多"
        trailing-icon="i-lucide-chevron-down"
        tabindex="-1"
      />
    </span>
  </div>
</template>
