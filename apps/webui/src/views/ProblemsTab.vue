<script setup lang="ts">
import UCard from "@nuxt/ui/components/Card.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";

const tips = [
  "抢票前，不要去提前抢还没有发售的票，会被B站封掉一段时间导致错过抢票。",
  "使用不同的多个账号抢票可以提高成功率。",
  "程序能保证用最快的速度发送订单请求，但是不保证这一次订单请求能够成功。所以不要完全依靠程序。",
  "现在各个平台抢票和秒杀机制都是进抽签池抽签，网速快发请求多快在拥挤的时候基本上没有效果。此时就要看你有没有足够的设备和账号来提高中签率。",
];
const links = [
  {
    href: "https://github.com/mikumifa/biliTickerBuy",
    title: "项目地址",
    sub: "mikumifa/biliTickerBuy",
    icon: "i-lucide-github",
  },
  {
    href: "https://github.com/mikumifa/biliTickerBuy/discussions",
    title: "讨论区 (Discussions)",
    sub: "分享经验、交流心得",
    icon: "i-lucide-messages-square",
  },
  {
    href: "https://github.com/mikumifa/biliTickerBuy/issues",
    title: "问题反馈 (Issues)",
    sub: "漏洞反馈与需求建议",
    icon: "i-lucide-bug",
  },
  {
    href: "https://github.com/mikumifa/biliTickerBuy/wiki/%E6%8A%A2%E7%A5%A8%E8%AF%B4%E6%98%8E",
    title: "文档说明 (Wiki)",
    sub: "查看抢票说明书",
    icon: "i-lucide-book-open-text",
  },
];
</script>

<template>
  <div class="space-y-4">
    <UCard :ui="{ body: 'p-4 sm:p-5' }">
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-lightbulb" class="size-4.5 text-primary" />
          <h3 class="text-base font-semibold">抢票经验分享</h3>
        </div>
      </template>
      <ul class="space-y-3">
        <li v-for="t in tips" :key="t" class="flex items-start gap-2.5 text-sm leading-relaxed">
          <UIcon name="i-lucide-circle-check" class="mt-0.5 size-4 shrink-0 text-primary" />
          <span class="text-toned">{{ t }}</span>
        </li>
      </ul>
    </UCard>

    <UCard :ui="{ body: 'p-4 sm:p-5' }">
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-link-2" class="size-4.5 text-primary" />
          <h3 class="text-base font-semibold">项目资源</h3>
        </div>
      </template>
      <div class="grid gap-3 sm:grid-cols-2">
        <a
          v-for="l in links"
          :key="l.href"
          :href="l.href"
          target="_blank"
          rel="noopener"
          class="group block rounded-xl focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary"
        >
          <UCard
            variant="soft"
            class="h-full transition duration-150 group-hover:border-primary/40 group-hover:bg-elevated"
            :ui="{ body: 'flex items-center gap-3 p-4' }"
          >
            <span
              class="flex size-10 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary"
            >
              <UIcon :name="l.icon" class="size-5" />
            </span>
            <span class="min-w-0 flex-1">
              <strong class="block text-sm font-semibold text-highlighted">{{ l.title }}</strong>
              <span class="mt-0.5 block truncate text-xs text-muted">{{ l.sub }}</span>
            </span>
            <UIcon
              name="i-lucide-arrow-up-right"
              class="size-4 shrink-0 text-muted transition group-hover:text-primary"
            />
          </UCard>
        </a>
      </div>
    </UCard>
  </div>
</template>
