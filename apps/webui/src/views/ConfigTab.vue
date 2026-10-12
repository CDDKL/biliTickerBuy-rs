<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { api, type AuthState, type PurchaseContext } from "../lib/api.ts";
import { ID_TYPES, yuan } from "../lib/format.ts";
import QrImage from "./QrImage.vue";

const auth = ref<AuthState | null>(null);
const error = ref("");
const notice = ref("");
const qr = ref<{ url: string; key: string } | null>(null);
const qrMessage = ref("");
const cookieText = ref("");
const phone = ref("");

async function guard(fn: () => Promise<void>) {
  error.value = "";
  notice.value = "";
  try {
    await fn();
  } catch (e) {
    error.value = e instanceof Error ? e.message : String(e);
  }
}
const refreshAuth = () =>
  guard(async () => {
    auth.value = await api.authState();
    phone.value = auth.value.phone;
  });

async function startQr() {
  await guard(async () => {
    const r = await api.qrStart();
    qr.value = { url: r.login_url, key: r.qrcode_key };
    qrMessage.value = "请使用哔哩哔哩 App 扫码";
    while (qr.value?.key === r.qrcode_key) {
      const p = await api.qrPoll(r.qrcode_key, 2000);
      if (p.status === "confirmed") {
        qr.value = null;
        notice.value = `登录成功：${p.name ?? ""}`;
        await refreshAuth();
        return;
      }
      if (p.status === "failed") {
        qr.value = null;
        error.value = p.message ?? "二维码已失效";
        return;
      }
      qrMessage.value = p.message ?? "等待扫码";
    }
  });
}
const importCookies = () =>
  guard(async () => {
    const r = await api.importCookies(cookieText.value);
    cookieText.value = "";
    notice.value = `已导入：${r.name}`;
    await refreshAuth();
  });
const savePhone = () =>
  guard(async () => void (await api.setPhone(phone.value), (notice.value = "手机号已保存")));
const switchTo = (uid: string) =>
  guard(async () => void (await api.switchAccount(uid), await refreshAuth()));
const remove = (uid: string) =>
  guard(async () => void (await api.removeAccount(uid), await refreshAuth()));

// ---- purchase config ----
const projectInput = ref("");
const date = ref("");
const ctx = ref<PurchaseContext | null>(null);
const ticketIndex = ref<number | null>(null);
const buyerIdx = ref<number[]>([]);
const addressIndex = ref(0);
const buyer = ref("");
const tel = ref("");
const generated = ref<{ name: string; identity: string } | null>(null);
const loading = ref(false);

const query = () =>
  guard(async () => {
    loading.value = true;
    try {
      ctx.value = await api.project(projectInput.value, date.value || undefined);
      ticketIndex.value = ctx.value.ticket_options.length ? 0 : null;
      buyerIdx.value = [];
      generated.value = null;
    } finally {
      loading.value = false;
    }
  });
const total = computed(() => {
  const t =
    ctx.value && ticketIndex.value != null ? ctx.value.ticket_options[ticketIndex.value] : null;
  return t ? yuan(t.price * Math.max(buyerIdx.value.length, 1)) : "";
});
const generate = () =>
  guard(async () => {
    if (!ctx.value || ticketIndex.value == null) throw new Error("请先查询活动并选择票档");
    generated.value = await api.generateConfig({
      project_id: ctx.value.project_id,
      ticket_index: ticketIndex.value,
      buyer_indices: buyerIdx.value,
      address_index: addressIndex.value,
      buyer: buyer.value,
      tel: tel.value,
    });
  });
onMounted(refreshAuth);
</script>

<template>
  <p v-if="error" class="error" role="alert">{{ error }}</p>
  <p v-if="notice" class="ok" role="status">{{ notice }}</p>
  <div class="card">
    <h3>账号</h3>
    <p data-testid="login-state">
      <template v-if="auth?.logged_in"
        >当前账号：<strong>{{ auth.name }}</strong
        >（UID {{ auth.uid }}，Lv{{ auth.level }}）</template
      >
      <template v-else>未登录</template>
    </p>
    <div class="row">
      <button class="primary" @click="startQr">扫码登录</button>
      <button @click="refreshAuth">刷新</button>
    </div>
    <div v-if="qr" class="row" style="margin-top: 12px">
      <QrImage :text="qr.url" label="登录二维码" />
      <span class="muted">{{ qrMessage }}</span>
      <button @click="qr = null">取消</button>
    </div>
    <details style="margin-top: 12px">
      <summary class="muted">导入 Cookie</summary>
      <textarea v-model="cookieText" placeholder="SESSDATA=...; bili_jct=..." style="width: 100%" />
      <button :disabled="!cookieText.trim()" @click="importCookies">导入</button>
    </details>
    <table v-if="auth?.accounts.length" style="margin-top: 12px">
      <thead>
        <tr>
          <th>UID</th>
          <th>昵称</th>
          <th>等级</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="a in auth.accounts" :key="a.uid">
          <td>{{ a.uid }}</td>
          <td>{{ a.name }}</td>
          <td>Lv{{ a.level }}</td>
          <td class="row">
            <button @click="switchTo(a.uid)">切换</button
            ><button @click="remove(a.uid)">删除</button>
          </td>
        </tr>
      </tbody>
    </table>
    <div class="row" style="margin-top: 12px">
      <label>联系手机号（风控验证用）<input v-model="phone" inputmode="tel" /></label>
      <button @click="savePhone">保存</button>
    </div>
  </div>

  <div class="card">
    <h3>活动与票档</h3>
    <div class="row">
      <label style="flex: 1"
        >活动链接或 ID<input
          v-model="projectInput"
          data-testid="project-input"
          placeholder="https://show.bilibili.com/platform/detail.html?id=..."
      /></label>
      <label v-if="ctx?.sales_dates.length"
        >日期
        <select v-model="date" @change="query">
          <option value="">全部日期</option>
          <option v-for="d in ctx.sales_dates" :key="d">{{ d }}</option>
        </select>
      </label>
      <button class="primary" :disabled="loading || !projectInput.trim()" @click="query">
        查询
      </button>
    </div>
    <template v-if="ctx">
      <p>
        <a :href="ctx.project_url" target="_blank" rel="noopener">{{ ctx.project_name }}</a>
        <span v-if="ctx.is_hot_project" class="badge">热门项目</span>
      </p>
      <label
        >票档
        <select v-model.number="ticketIndex" data-testid="ticket-select">
          <option v-for="(t, i) in ctx.ticket_options" :key="i" :value="i">{{ t.display }}</option>
        </select>
      </label>
      <fieldset style="margin-top: 12px; border: 1px solid var(--border); border-radius: 8px">
        <legend class="muted">实名购票人</legend>
        <label v-for="(b, i) in ctx.buyers" :key="i" class="row" style="flex-direction: row">
          <input v-model="buyerIdx" type="checkbox" :value="i" />{{ b.name }}（{{
            ID_TYPES[b.id_type ?? 0] ?? "证件"
          }}）
        </label>
        <p v-if="!ctx.buyers.length" class="muted">账号下没有实名购票人，请先在 B 站添加。</p>
      </fieldset>
      <div class="grid" style="margin-top: 12px">
        <label
          >收货地址
          <select v-model.number="addressIndex">
            <option v-for="(a, i) in ctx.addresses" :key="i" :value="i">
              {{ a.name }} {{ a.phone }} {{ a.prov }}{{ a.city }}{{ a.area }}{{ a.addr }}
            </option>
          </select>
        </label>
        <label>联系人姓名<input v-model="buyer" data-testid="buyer-name" /></label>
        <label>联系人电话<input v-model="tel" data-testid="buyer-tel" inputmode="tel" /></label>
      </div>
      <div class="row" style="margin-top: 12px">
        <button class="primary" data-testid="generate" @click="generate">生成配置</button>
        <span class="muted">合计 {{ total }}</span>
      </div>
      <p v-if="generated" class="ok" data-testid="generated">
        已保存配置 {{ generated.name }} · {{ generated.identity }}
      </p>
    </template>
  </div>
</template>
