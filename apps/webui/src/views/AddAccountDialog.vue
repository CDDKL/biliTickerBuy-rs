<script setup lang="ts">
import UBadge from "@nuxt/ui/components/Badge.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import UModal from "@nuxt/ui/components/Modal.vue";
import type { ModalProps } from "@nuxt/ui/components/Modal.vue";
import USeparator from "@nuxt/ui/components/Separator.vue";
import UTextarea from "@nuxt/ui/components/Textarea.vue";
import { useIntervalFn } from "@vueuse/core";
import { onBeforeUnmount, onMounted, ref } from "vue";
import { api, type AuthState } from "../lib/api.ts";
import { useAction, useNotify } from "../lib/feedback.ts";
import QrImage from "./QrImage.vue";

const emit = defineEmits<{
  close: [];
  auth: [state: AuthState];
  notice: [message: string];
}>();

const AUTH_POLL_MS = 1000;
const QR_POLL_TIMEOUT_MS = 2000;

const notify = useNotify();
const qrAction = useAction();
const importAction = useAction();
const qr = ref<{ url: string; key: string } | null>(null);
const qrMessage = ref("");
const cookieText = ref("");
const auth = ref<AuthState | null>(null);
let alive = true;
let qrToken = 0;

/** Extra test attribute forwarded to the dialog content element. */
const dialogContent = { "data-testid": "add-account-dialog" } as unknown as ModalProps["content"];

/** Accessible label and test id forwarded to the dialog close button. */
const dialogClose = {
  "aria-label": "关闭添加账号",
  "data-testid": "add-account-close",
} as unknown as ModalProps["close"];

/** Waits for the specified number of milliseconds. */
const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** Stores a fresh auth state and notifies the parent so the account card stays in sync. */
function applyAuth(next: AuthState) {
  auth.value = next;
  emit("auth", next);
}

/** Fetches the latest auth state, updates local state and emits it to the parent. */
async function syncAuth(): Promise<AuthState> {
  const next = await api.authState();
  if (alive) applyAuth(next);
  return next;
}

/** Polls auth state until the predicate holds or attempts run out. */
async function pollAuth(
  predicate: (state: AuthState) => boolean,
  attempts = 10,
  intervalMs = 1000,
): Promise<AuthState> {
  let latest = await syncAuth();
  for (let attempt = 0; attempt < attempts && !predicate(latest); attempt++) {
    await wait(intervalMs);
    if (!alive) return latest;
    latest = await syncAuth();
  }
  return latest;
}

/** Returns the key of the QR code currently displayed in the dialog. */
function currentQrKey() {
  return qr.value?.key;
}

/** Requests a fresh login QR code and polls it until confirmed, expired or cancelled. */
async function startQr() {
  const token = ++qrToken;
  qr.value = null;
  qrMessage.value = "正在获取二维码...";
  const started = await qrAction.run(async () => {
    const r = await api.qrStart();
    if (!alive || token !== qrToken) return null;
    qr.value = { url: r.login_url, key: r.qrcode_key };
    qrMessage.value = "请使用哔哩哔哩 App 扫码";
    return r.qrcode_key;
  });
  if (!started) return;
  try {
    while (alive && token === qrToken && currentQrKey() === started) {
      const p = await api.qrPoll(started, QR_POLL_TIMEOUT_MS);
      if (!alive || token !== qrToken) return;
      if (p.status === "confirmed") {
        qr.value = null;
        const uid = p.uid;
        await pollAuth((state) =>
          uid ? state.accounts.some((a) => a.uid === uid) : state.logged_in,
        );
        if (!alive || token !== qrToken) return;
        emit("notice", `登录成功：${p.name ?? ""}`);
        emit("close");
        return;
      }
      if (p.status === "failed") {
        qr.value = null;
        const message = p.message ?? "二维码已失效";
        qrMessage.value = message;
        notify.error(message);
        return;
      }
      qrMessage.value = p.message ?? "等待扫码";
    }
  } catch (e) {
    if (!alive || token !== qrToken) return;
    notify.error(e);
  }
}

/** Imports a cookie header string and waits for the new account to appear. */
async function importCookies() {
  if (!cookieText.value.trim() || importAction.loading) return;
  await importAction.run(async () => {
    const r = await api.importCookies(cookieText.value);
    cookieText.value = "";
    await pollAuth((state) => state.accounts.some((a) => a.uid === r.uid));
    if (!alive) return;
    emit("notice", `已导入：${r.name}`);
    emit("close");
  });
}

/** Closes the dialog when the underlying modal requests it. */
function onOpenChange(open: boolean) {
  if (!open) emit("close");
}

const { pause: pauseAuthPoll } = useIntervalFn(() => {
  if (!alive) return;
  syncAuth().catch(() => {});
}, AUTH_POLL_MS);

onMounted(() => {
  syncAuth().catch(() => {});
  void startQr();
});

onBeforeUnmount(() => {
  alive = false;
  qrToken++;
  pauseAuthPoll();
});
</script>

<template>
  <UModal
    :open="true"
    :portal="false"
    title="添加账号"
    description="使用哔哩哔哩 App 扫码登录，或导入 Cookie。"
    :content="dialogContent"
    :close="dialogClose"
    :ui="{ overlay: 'z-50', content: 'max-w-lg z-50' }"
    @update:open="onOpenChange"
  >
    <template #body>
      <div class="space-y-4">
        <div class="space-y-2">
          <div class="flex flex-wrap items-center justify-between gap-2 text-sm">
            <p class="text-muted">
              已登录
              <span class="font-semibold text-highlighted" data-testid="add-account-count">{{
                auth?.accounts.length ?? 0
              }}</span>
              个账号
            </p>
            <UBadge v-if="auth?.logged_in" color="success" variant="subtle" size="sm">
              已连接
            </UBadge>
          </div>
          <div
            v-if="auth?.accounts.length"
            class="flex flex-wrap gap-1.5"
            data-testid="add-account-list"
          >
            <UBadge
              v-for="account in auth.accounts"
              :key="account.uid"
              color="neutral"
              variant="subtle"
              size="sm"
              data-testid="add-account-item"
            >
              {{ account.name }}({{ account.uid }})
            </UBadge>
          </div>
          <p v-else class="text-xs text-muted" data-testid="add-account-empty">暂无已登录账号</p>
        </div>

        <section class="space-y-2">
          <div class="flex items-center gap-2 text-sm font-semibold text-highlighted">
            <UIcon name="i-lucide-qr-code" class="size-4 text-primary" />
            扫码登录
          </div>
          <div
            class="flex flex-wrap items-center gap-4 rounded-xl border border-default bg-elevated/50 p-4"
          >
            <div v-if="qr" class="rounded-lg bg-white p-2 shadow-sm" data-testid="qr-code">
              <QrImage :text="qr.url" label="登录二维码" />
            </div>
            <div class="space-y-2">
              <p class="text-sm font-medium">{{ qrMessage }}</p>
              <p v-if="qr" class="text-xs text-muted">请使用哔哩哔哩 App 扫描二维码并确认登录</p>
              <UButton
                :color="qrAction.success ? 'success' : 'neutral'"
                variant="soft"
                size="sm"
                :icon="
                  qrAction.success
                    ? 'i-lucide-circle-check'
                    : qrAction.loading
                      ? undefined
                      : 'i-lucide-refresh-cw'
                "
                :label="qrAction.loading ? '获取中...' : qrAction.success ? '已刷新' : '刷新二维码'"
                :loading="qrAction.loading"
                :disabled="qrAction.loading || qrAction.success"
                data-testid="qr-refresh"
                @click="startQr"
              />
            </div>
          </div>
        </section>

        <USeparator />

        <section class="space-y-2">
          <div class="flex items-center gap-2 text-sm font-semibold text-highlighted">
            <UIcon name="i-lucide-key-round" class="size-4 text-primary" />
            导入 Cookie
          </div>
          <UTextarea
            v-model="cookieText"
            :rows="3"
            class="w-full"
            placeholder="SESSDATA=...; bili_jct=..."
            aria-label="Cookie 内容"
            data-testid="cookie-input"
          />
          <UButton
            :color="importAction.success ? 'success' : 'primary'"
            variant="soft"
            size="sm"
            :icon="
              importAction.success
                ? 'i-lucide-circle-check'
                : importAction.loading
                  ? undefined
                  : 'i-lucide-import'
            "
            :label="importAction.loading ? '导入中...' : importAction.success ? '已导入' : '导入'"
            :loading="importAction.loading"
            :disabled="!cookieText.trim() || importAction.loading || importAction.success"
            data-testid="import-cookie"
            @click="importCookies"
          />
        </section>
      </div>
    </template>
  </UModal>
</template>
