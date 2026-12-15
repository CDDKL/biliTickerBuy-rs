<script setup lang="ts">
import UBadge from "@nuxt/ui/components/Badge.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UModal from "@nuxt/ui/components/Modal.vue";
import type { ModalProps } from "@nuxt/ui/components/Modal.vue";
import UTable from "@nuxt/ui/components/Table.vue";
import type { TableColumn } from "@nuxt/ui/components/Table.vue";
import type { AccountSummary } from "../lib/api.ts";
import type { ActionStatus } from "../lib/feedback.ts";

const props = defineProps<{
  accounts: AccountSummary[];
  currentUid?: string;
  actionStatus?: (uid: string) => ActionStatus;
}>();

const emit = defineEmits<{
  close: [];
  remove: [uid: string];
}>();

/** Returns the current removal phase for an account row. */
function statusOf(uid: string): ActionStatus {
  return props.actionStatus?.(uid) ?? "idle";
}

/** Columns describing each logged-in account row. */
const accountColumns: TableColumn<AccountSummary>[] = [
  { id: "uid", accessorKey: "uid", header: "UID" },
  { id: "name", accessorKey: "name", header: "昵称" },
  { id: "level", accessorKey: "level", header: "等级" },
  { id: "actions", header: "" },
];

/** Extra test attribute forwarded to the dialog content element. */
const dialogContent = { "data-testid": "account-list-dialog" } as unknown as ModalProps["content"];

/** Accessible label and test id forwarded to the dialog close button. */
const dialogClose = {
  "aria-label": "关闭账号列表",
  "data-testid": "account-list-close",
} as unknown as ModalProps["close"];

/** Closes the dialog when the underlying modal requests it. */
function onOpenChange(open: boolean) {
  if (!open) emit("close");
}
</script>

<template>
  <UModal
    :open="true"
    :portal="false"
    title="已登录账号"
    description="可在此查看全部已登录账号并移除不需要的账号。"
    :content="dialogContent"
    :close="dialogClose"
    :ui="{ overlay: 'z-50', content: 'max-w-2xl z-50' }"
    @update:open="onOpenChange"
  >
    <template #body>
      <UTable
        v-if="accounts.length"
        :data="accounts"
        :columns="accountColumns"
        :ui="{ tr: 'hover:bg-elevated/40' }"
      >
        <template #name-cell="{ row }">
          <div class="flex items-center gap-2">
            <span class="font-medium text-highlighted">{{ row.original.name }}</span>
            <UBadge
              v-if="row.original.uid === currentUid"
              color="primary"
              variant="subtle"
              size="sm"
            >
              当前
            </UBadge>
          </div>
        </template>
        <template #level-cell="{ row }">
          <UBadge color="neutral" variant="subtle" size="sm">Lv{{ row.original.level }}</UBadge>
        </template>
        <template #actions-cell="{ row }">
          <div class="flex justify-end">
            <UButton
              :color="statusOf(row.original.uid) === 'success' ? 'success' : 'error'"
              :variant="statusOf(row.original.uid) === 'success' ? 'soft' : 'ghost'"
              size="xs"
              :icon="
                statusOf(row.original.uid) === 'success'
                  ? 'i-lucide-circle-check'
                  : 'i-lucide-trash-2'
              "
              :label="
                statusOf(row.original.uid) === 'loading'
                  ? '移除中...'
                  : statusOf(row.original.uid) === 'success'
                    ? '已移除'
                    : '移除'
              "
              :loading="statusOf(row.original.uid) === 'loading'"
              :disabled="statusOf(row.original.uid) !== 'idle'"
              :data-testid="`remove-account-${row.original.uid}`"
              @click="emit('remove', row.original.uid)"
            />
          </div>
        </template>
      </UTable>
      <p v-else class="py-8 text-center text-sm text-muted">暂无已登录账号</p>
    </template>
  </UModal>
</template>
