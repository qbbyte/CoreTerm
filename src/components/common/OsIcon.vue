<script setup lang="ts">
/**
 * 系统图标：优先用 `assets/os/` 里的官方彩色 SVG，缺图时退回单色矢量。
 *
 * 为什么是「文件 + 内联渲染」而不是 `<img src>`：内联进 DOM 才能被 CSS 控制尺寸，
 * 也不会为每个图标发一次请求；同时保留 `v-html` 之外的降级路径——没有官方图的
 * 发行版（Alma、openSUSE、NixOS、Gentoo、Manjaro）继续走单色 path，颜色由外层
 * 的分组/品牌色决定，两者在同一张表里不会互相打架。
 */

import { computed } from "vue";
import { Server } from "lucide-vue-next";

import { OS_GLYPHS, slugOf } from "./osGlyphs";

/** 官方彩色 SVG：文件名就是 Simple Icons 的 slug */
const RAW = import.meta.glob("../../assets/os/*.svg", {
  eager: true,
  query: "?raw",
  import: "default",
}) as Record<string, string>;

const ART: Record<string, string> = {};
for (const [path, text] of Object.entries(RAW)) {
  const slug = path
    .split("/")
    .pop()!
    .replace(/\.svg$/, "");
  // 去掉 XML 声明与 DOCTYPE，剩下的 <svg> 才能安全地塞进 DOM
  ART[slug] = String(text)
    .replace(/<\?xml[\s\S]*?\?>/g, "")
    .replace(/<!DOCTYPE[\s\S]*?>/gi, "")
    .trim();
}

const props = withDefaults(
  defineProps<{ os?: string; distro?: string; size?: number; name?: string }>(),
  { os: "", distro: "", size: 14, name: "" }
);

const slug = computed(() => slugOf(props.distro, props.os));
const art = computed(() => ART[slug.value] ?? "");
const glyph = computed(() => OS_GLYPHS[slug.value] ?? "");
const title = computed(() => props.name || props.distro || props.os || "系统未知");

/** 纯黑 logo（Apple）压在深色底上会消失，垫一块浅色小底 */
const CHIP = new Set(["apple"]);
const needsChip = computed(() => CHIP.has(slug.value));
</script>

<template>
  <span
    class="osicon"
    :class="{ chip: needsChip && art }"
    :title="title"
    :style="{ width: `${size}px`, height: `${size}px` }"
  >
    <!-- 官方彩色 SVG：原样内联，viewBox 各不相同，靠 CSS 缩放。
         内容是打包期 import 的本地资源，不来自用户输入，v-html 在这里是安全的 -->
    <!-- eslint-disable-next-line vue/no-v-html -->
    <span v-if="art" class="art" v-html="art" />

    <!-- 没有官方图的发行版：单色字形，跟着外层 color 走 -->
    <svg
      v-else-if="glyph"
      :width="size"
      :height="size"
      viewBox="0 0 24 24"
      fill="currentColor"
      aria-hidden="true"
    >
      <path :d="glyph" />
    </svg>

    <Server v-else :size="size" :stroke-width="1.5" />
  </span>
</template>

<style scoped>
.osicon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  line-height: 0;
  flex: 0 0 auto;
}

/* v-html 进来的节点拿不到 scoped 属性，只能 :deep 进去 */
.art,
.art :deep(svg) {
  display: block;
  width: 100%;
  height: 100%;
}

.chip {
  border-radius: 5px;
  background: rgba(255, 255, 255, 0.94);
  box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.06) inset;
  padding: 1px;
}
</style>
