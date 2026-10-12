<script setup lang="ts">
import QRCode from "qrcode";
import { ref, watchEffect } from "vue";

const props = defineProps<{ text: string; label?: string }>();
const src = ref("");
watchEffect(async () => {
  src.value = props.text ? await QRCode.toDataURL(props.text, { margin: 1, width: 200 }) : "";
});
</script>

<template>
  <img v-if="src" :src="src" :alt="label ?? '二维码'" width="200" height="200" data-testid="qr" />
</template>
