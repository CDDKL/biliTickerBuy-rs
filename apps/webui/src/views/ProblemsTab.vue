<script setup lang="ts">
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
  },
  {
    href: "https://github.com/mikumifa/biliTickerBuy/discussions",
    title: "讨论区 (Discussions)",
    sub: "分享经验、交流心得",
  },
  {
    href: "https://github.com/mikumifa/biliTickerBuy/issues",
    title: "问题反馈 (Issues)",
    sub: "漏洞反馈与需求建议",
  },
  {
    href: "https://github.com/mikumifa/biliTickerBuy/wiki/%E6%8A%A2%E7%A5%A8%E8%AF%B4%E6%98%8E",
    title: "文档说明 (Wiki)",
    sub: "查看抢票说明书",
  },
];
</script>

<template>
  <div class="card">
    <h3>抢票经验分享</h3>
    <ul>
      <li v-for="t in tips" :key="t">{{ t }}</li>
    </ul>
  </div>
  <div class="card">
    <h3>项目资源</h3>
    <div class="grid">
      <a
        v-for="l in links"
        :key="l.href"
        :href="l.href"
        target="_blank"
        rel="noopener"
        class="card"
      >
        <strong>{{ l.title }}</strong>
        <div class="muted">{{ l.sub }}</div>
      </a>
    </div>
  </div>
</template>
