<script setup lang="ts">
import UButton from "@nuxt/ui/components/Button.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import { onClickOutside, useEventListener } from "@vueuse/core";
import { computed, nextTick, ref, useAttrs, useTemplateRef, watch, type CSSProperties } from "vue";
import { useHistory } from "../lib/history.ts";

defineOptions({ inheritAttrs: false });

interface HistoryOption {
  key: string | number;
  label: string;
  value: string;
}

const props = defineProps<{
  modelValue: string;
  historyKey?: string;
  maxItems?: number;
  displayValue?: string;
  /** Caller-supplied dropdown entries; when set, raw string history is bypassed. */
  options?: HistoryOption[];
}>();

const emit = defineEmits<{
  "update:modelValue": [value: string];
  removeOption: [key: string | number];
}>();

const attrs = useAttrs();
const root = useTemplateRef<HTMLElement>("root");
const menu = useTemplateRef<HTMLElement>("menu");
const history = useHistory(props.historyKey ?? "", props.maxItems ?? 20);
const open = ref(false);
const typed = ref(false);
const focused = ref(false);
const menuStyle = ref<CSSProperties>({});

/** Whether the dropdown is driven by caller-supplied options instead of raw history. */
const custom = computed(() => props.options != null);

/** Unified dropdown entries derived from custom options or stored history items. */
const allOptions = computed<HistoryOption[]>(() =>
  props.options
    ? props.options
    : history.items.value.map((item) => ({ key: item, label: item, value: item })),
);

/** Value shown in the input: full value while editing, formatted display value otherwise. */
const shownValue = computed(() =>
  focused.value ? props.modelValue : (props.displayValue ?? props.modelValue),
);

/** Attributes merged onto the wrapping element (layout classes and styles). */
const wrapperAttrs = computed(() => ({
  class: attrs.class,
  style: attrs.style,
}));

/** Attributes forwarded to the inner input, preserving test ids and native event props. */
const inputAttrs = computed(() => {
  const { class: _class, style: _style, ...rest } = attrs;
  return rest;
});

const query = computed(() => props.modelValue.trim());
const hasQuery = computed(() => query.value.length > 0);
const filtered = computed(() => {
  if (!typed.value || !hasQuery.value) return allOptions.value;
  const keyword = query.value.toLowerCase();
  return allOptions.value.filter(
    (option) =>
      option.label.toLowerCase().includes(keyword) || option.value.toLowerCase().includes(keyword),
  );
});
const canCreate = computed(
  () =>
    !custom.value && typed.value && hasQuery.value && !history.items.value.includes(query.value),
);

/** Anchors the teleported dropdown below the input, flipping above when space runs out. */
function updateMenuPosition() {
  const rect = root.value?.getBoundingClientRect();
  if (!rect) return;
  const gap = 6;
  const menuHeight = menu.value?.offsetHeight ?? 0;
  const spaceBelow = window.innerHeight - rect.bottom;
  const openAbove = menuHeight > 0 && spaceBelow < menuHeight + gap && rect.top > menuHeight + gap;
  const left = Math.max(8, Math.min(rect.left, window.innerWidth - rect.width - 8));
  const shared: CSSProperties = {
    position: "fixed",
    left: `${left}px`,
    width: `${rect.width}px`,
  };
  menuStyle.value = openAbove
    ? { ...shared, bottom: `${window.innerHeight - rect.top + gap}px` }
    : { ...shared, top: `${rect.bottom + gap}px` };
}

/** Opens the history dropdown and shows all entries until the user types. */
function openMenu() {
  focused.value = true;
  open.value = true;
  typed.value = false;
}

/** Closes the dropdown, marks the input blurred and saves the value to history. */
function closeAndRemember() {
  focused.value = false;
  open.value = false;
  typed.value = false;
  if (!custom.value && hasQuery.value) history.add(query.value);
}

/** Handles text changes from the input, filtering history and offering a new-value action. */
function onUpdate(value: string | undefined) {
  emit("update:modelValue", value ?? "");
  typed.value = true;
  open.value = true;
}

/** Selects a dropdown entry, optionally moves it to the front of history, and closes the menu. */
function select(option: HistoryOption) {
  emit("update:modelValue", option.value);
  if (!custom.value) history.add(option.value);
  open.value = false;
  typed.value = false;
}

/** Removes one dropdown entry while keeping the dropdown open. */
function removeItem(option: HistoryOption) {
  if (custom.value) emit("removeOption", option.key);
  else history.remove(option.value);
  open.value = true;
}

/** Adds the current typed value to history and closes the dropdown. */
function create() {
  if (!hasQuery.value) return;
  history.add(query.value);
  open.value = false;
  typed.value = false;
}

/** Handles Enter and Escape shortcuts inside the history input. */
function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    open.value = false;
    typed.value = false;
    return;
  }
  if (event.key !== "Enter" || !open.value) return;
  const exact = allOptions.value.find((option) => option.value === query.value);
  if (exact) {
    select(exact);
  } else if (canCreate.value) {
    create();
  }
}

/** Closes the dropdown when focus moves outside the input and its teleported menu. */
function onFocusOut(event: FocusEvent) {
  const next = event.relatedTarget as Node | null;
  if (next && (root.value?.contains(next) || menu.value?.contains(next))) return;
  closeAndRemember();
}

watch(
  () => [open.value, filtered.value.length, canCreate.value] as const,
  async ([isOpen]) => {
    if (!isOpen) return;
    await nextTick();
    updateMenuPosition();
  },
);
useEventListener(window, "resize", updateMenuPosition);
useEventListener(window, "scroll", updateMenuPosition, true);
onClickOutside(root, () => closeAndRemember(), { ignore: [menu] });
</script>

<template>
  <div
    ref="root"
    class="relative w-full"
    v-bind="wrapperAttrs"
    data-history-input
    @focusout="onFocusOut"
  >
    <UInput
      class="w-full"
      v-bind="inputAttrs"
      :model-value="shownValue"
      @update:model-value="onUpdate"
      @focus="openMenu"
      @click="openMenu"
      @keydown="onKeydown"
    />
    <Teleport to="body">
      <div
        v-if="open && (filtered.length || canCreate)"
        ref="menu"
        data-testid="history-dropdown"
        class="pointer-events-auto z-[100] overflow-hidden rounded-lg bg-default shadow-lg ring ring-default"
        :style="menuStyle"
        @pointerdown.stop
      >
        <div class="max-h-60 overflow-y-auto p-1">
          <div v-for="option in filtered" :key="option.key" class="flex items-center gap-1">
            <UButton
              color="neutral"
              variant="ghost"
              size="sm"
              class="min-w-0 flex-1 justify-start font-normal"
              :label="option.label"
              data-testid="history-option"
              @mousedown.prevent
              @click="select(option)"
            />
            <UButton
              color="neutral"
              variant="ghost"
              size="sm"
              square
              icon="i-lucide-x"
              :aria-label="`删除历史记录 ${option.label}`"
              data-testid="history-delete"
              @mousedown.prevent
              @click.stop="removeItem(option)"
            />
          </div>
          <UButton
            v-if="canCreate"
            color="primary"
            variant="ghost"
            size="sm"
            icon="i-lucide-plus"
            class="w-full justify-start font-normal"
            :label="`添加“${query}”`"
            data-testid="history-create"
            @mousedown.prevent
            @click="create"
          />
        </div>
      </div>
    </Teleport>
  </div>
</template>
