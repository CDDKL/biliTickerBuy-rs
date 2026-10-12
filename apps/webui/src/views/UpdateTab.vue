<script setup lang="ts">
import { ref } from "vue";
import { api, type ReleaseInfo } from "../lib/api.ts";

const channel = ref<"stable" | "prerelease">("stable");
const current = ref("");
const update = ref<ReleaseInfo | null | undefined>(undefined);
const err = ref("");
const busy = ref(false);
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
  <div class="card">
    <h3>检查更新</h3>
    <div class="row">
      <select v-model="channel">
        <option value="stable">正式版</option>
        <option value="prerelease">预发布</option>
      </select>
      <button class="primary" data-testid="check-update" :disabled="busy" @click="check">
        检查
      </button>
    </div>
    <p v-if="err" class="error" role="alert">{{ err }}</p>
    <div v-if="update" data-testid="update-result">
      <p>
        发现新版本 <strong>{{ update.tag_name }}</strong
        >（当前 {{ current }}）
      </p>
      <a :href="update.html_url" target="_blank" rel="noopener">查看发布页</a>
      <pre class="log">{{ update.body }}</pre>
      <ul>
        <li v-for="a in update.assets" :key="a.name">
          <a :href="a.browser_download_url">{{ a.name }}</a>
        </li>
      </ul>
    </div>
    <p v-else-if="update === null" data-testid="update-result">已是最新版本（{{ current }}）</p>
  </div>
</template>
