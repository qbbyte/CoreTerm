<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { Plus, X } from "lucide-vue-next";
import { store, closeTab, moveTab, selectTab } from "../store";

// 在纯浏览器环境（如 vite 预览）下 window API 不存在，避免模块顶层崩溃
const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const win = inTauri ? getCurrentWindow() : null;

/**
 * 最大化时按钮要变成「还原」，否则点了之后看不出状态，
 * 也容易以为窗口没法还原。状态由 Rust 侧的 resize 事件回推，
 * 拖边、双击标题栏、系统快捷键改窗口大小都能同步。
 */
const maximized = ref(false);
let unlistenResize: UnlistenFn | null = null;

onMounted(async () => {
  if (!win) return;
  maximized.value = await win.isMaximized();
  unlistenResize = await win.onResized(async () => {
    maximized.value = await win!.isMaximized();
  });
});
onUnmounted(() => unlistenResize?.());

function newSession() {
  store.ui.editing = null;
  store.ui.newSessionOpen = true;
}

async function minimize() {
  await win?.minimize();
}
async function toggleMax() {
  await win?.toggleMaximize();
}
async function closeWin() {
  await win?.close();
}

const tabsRef = ref<HTMLElement | null>(null);

/**
 * 标签多了以后横向溢出，原来 overflow: hidden 会直接把后面的标签吃掉，
 * 没有滚动也没有下拉，用户根本不知道还开着几个。这里改成可横向滚动。
 */
function onTabsWheel(e: WheelEvent) {
  const el = tabsRef.value;
  if (!el || el.scrollWidth <= el.clientWidth || !e.deltaY) return;
  el.scrollLeft += e.deltaY;
  e.preventDefault();
}

/** 切换标签时把它滚进视野，否则新开的标签落在裁切线外面看不见 */
watch(
  () => store.activeTab,
  async () => {
    await nextTick();
    tabsRef.value
      ?.querySelector(".tab-active")
      ?.scrollIntoView({ inline: "nearest", block: "nearest", behavior: "smooth" });
  }
);

/* ---------------- 拖动标签换位：源下标 + 当前悬停的目标下标 ---------------- */
const dragFrom = ref<number | null>(null);
const dragOver = ref<number | null>(null);

function startDrag(e: DragEvent, i: number) {
  dragFrom.value = i;
  if (!e.dataTransfer) return;
  e.dataTransfer.effectAllowed = "move";
  // WebView2 里不写一条数据，dragstart 不算成立
  e.dataTransfer.setData("text/plain", store.tabs[i].id);
}

function overTab(e: DragEvent, i: number) {
  if (dragFrom.value === null || dragFrom.value === i) return;
  e.preventDefault();
  dragOver.value = i;
}

function dropTab(i: number) {
  const from = dragFrom.value;
  dragFrom.value = null;
  dragOver.value = null;
  if (from !== null) moveTab(from, i);
}

function endDrag() {
  dragFrom.value = null;
  dragOver.value = null;
}
</script>

<template>
  <header class="title-bar glass-bar">
    <div class="brand" data-tauri-drag-region>
      <span class="logo" aria-hidden="true">
        <svg viewBox="0 0 24 24" width="16" height="16">
          <defs>
            <linearGradient id="ct-logo-g" x1="0.15" y1="0" x2="0.7" y2="1">
              <stop offset="0" stop-color="#5B8BFF" />
              <stop offset="0.55" stop-color="#2F6BFF" />
              <stop offset="1" stop-color="#1F57D8" />
            </linearGradient>
          </defs>
          <rect width="24" height="24" rx="6.2" fill="url(#ct-logo-g)" />
          <path
            d="M7.3 7.05 L13.35 12 L7.3 16.95"
            fill="none"
            stroke="#fff"
            stroke-width="2.3"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
          <path
            d="M14.7 16.95 H19.2"
            fill="none"
            stroke="#fff"
            stroke-width="2.3"
            stroke-linecap="round"
          />
        </svg>
      </span>
      <span class="brand-name" data-tauri-drag-region>CoreTerm</span>
    </div>

    <nav ref="tabsRef" class="tabs" @wheel="onTabsWheel">
      <div
        v-for="(t, i) in store.tabs"
        :key="t.id"
        class="tab"
        :class="{
          'tab-active': t.id === store.activeTab,
          'tab-drag': dragFrom === i,
          'tab-over': dragOver === i,
        }"
        draggable="true"
        @click="selectTab(t.id)"
        @mousedown.middle.prevent="closeTab(t.id)"
        @dragstart="startDrag($event, i)"
        @dragover="overTab($event, i)"
        @dragleave="dragOver = null"
        @drop.prevent="dropTab(i)"
        @dragend="endDrag"
      >
        <span class="dot" :class="t.status === 'online' ? 'dot-online' : 'dot-offline'"></span>
        <span class="tab-name ellipsis">{{ t.name }}</span>
        <button class="tab-close" title="关闭" @click.stop="closeTab(t.id)">
          <X :size="11" :stroke-width="1.5" />
        </button>
      </div>
    </nav>

    <!-- 放在滚动区外面：标签滚走时「+」不能跟着滚出去 -->
    <button class="tab-add" title="新建会话（Ctrl+T）" @click="newSession">
      <Plus :size="13" :stroke-width="1.5" />
    </button>

    <div class="spacer" data-tauri-drag-region></div>

    <div class="win-controls">
      <button class="win-btn" title="最小化" aria-label="最小化" @click="minimize">
        <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M1.6 5.05h6.8" /></svg>
      </button>
      <button
        class="win-btn"
        :title="maximized ? '还原' : '最大化'"
        :aria-label="maximized ? '还原' : '最大化'"
        @click="toggleMax"
      >
        <!-- 还原态：两个错位的方框，和 Windows 的还原图标同一个读法 -->
        <svg v-if="maximized" viewBox="0 0 10 10" aria-hidden="true">
          <rect x="1.2" y="3.6" width="5.2" height="5.2" rx="1.1" />
          <path
            d="M3.6 3.35V2.3a1.1 1.1 0 0 1 1.1-1.1h3a1.1 1.1 0 0 1 1.1 1.1v3a1.1 1.1 0 0 1-1.1 1.1H6.55"
          />
        </svg>
        <svg v-else viewBox="0 0 10 10" aria-hidden="true">
          <rect x="1.6" y="1.6" width="6.8" height="6.8" rx="1.3" />
        </svg>
      </button>
      <button class="win-btn win-close" title="关闭" aria-label="关闭" @click="closeWin">
        <svg viewBox="0 0 10 10" aria-hidden="true">
          <path d="M2.3 2.3l5.4 5.4M7.7 2.3l-5.4 5.4" />
        </svg>
      </button>
    </div>
  </header>
</template>

<style scoped>
.title-bar {
  display: flex;
  align-items: center;
  height: var(--h-titlebar);
  padding-left: 16px;
  /* 用 inset 描边代替 border-bottom：激活标签的白底能盖住它，与内容区连成一体 */
  box-shadow: inset 0 -1px 0 var(--glass-border);
  overflow: hidden;
}

.brand {
  display: flex;
  align-items: center;
  gap: 7px;
  padding-right: 14px;
  flex: 0 0 auto;
}
.logo {
  width: 16px;
  height: 16px;
  display: grid;
  place-items: center;
  flex: 0 0 auto;
}
.logo svg {
  display: block;
  filter: drop-shadow(0 1px 1.5px rgba(47, 107, 255, 0.35));
}
.brand-name {
  font-size: var(--fs-12);
  font-weight: 600;
  letter-spacing: 0.04em;
  color: var(--c-text-primary);
}

/* 标签是圆角胶囊：与工作区卡片同一套圆角语言，选中态用白底 + 细边，
   不再用贴底下划线（那会把标题栏和卡片切成两条硬线） */
.tabs {
  display: flex;
  align-items: center;
  gap: 4px;
  height: 100%;
  min-width: 0;
  flex: 0 1 auto;
  /* 标签溢出时横向滚动（滚轮也能滚），不再直接裁掉 */
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}
.tabs::-webkit-scrollbar {
  display: none;
}

.tab {
  position: relative;
  display: flex;
  align-items: center;
  gap: 6px;
  height: 28px;
  padding: 0 6px 0 11px;
  min-width: 104px;
  max-width: 190px;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
  transition:
    color var(--dur-fast) var(--ease),
    background var(--dur-fast) var(--ease);
}
.tab:hover {
  color: var(--c-text-primary);
  background: var(--c-hover-weak);
}
/* 选中：白底胶囊 + 细边，和下面的工作区卡片连成一体 */
.tab-active,
.tab-active:hover {
  color: var(--c-text-primary);
  background: var(--c-bg-surface);
  box-shadow:
    inset 0 0 0 1px var(--c-border-subtle),
    var(--shadow-card);
}
.tab-name {
  font-size: var(--fs-12);
  flex: 1 1 auto;
}
/* 拖动换位：被拖的那颗半透明，落点用一条左侧强调线提示 */
.tab-drag {
  opacity: 0.45;
}
.tab-over {
  box-shadow: inset 2px 0 0 var(--c-accent);
}
.tab-close {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
  opacity: 0;
  transition:
    opacity var(--dur-fast),
    background var(--dur-fast);
}
.tab:hover .tab-close,
.tab-active .tab-close {
  opacity: 1;
}
.tab-close:hover {
  background: var(--c-bg-sunken);
  color: var(--c-text-primary);
}

.tab-add {
  display: flex;
  align-items: center;
  justify-content: center;
  align-self: center;
  flex: 0 0 auto;
  width: 28px;
  height: 28px;
  margin-left: 2px;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
  transition:
    background var(--dur-fast),
    color var(--dur-fast);
}
.tab-add:hover {
  background: var(--c-hover-weak);
  color: var(--c-text-primary);
}

.spacer {
  flex: 1 1 auto;
  height: 100%;
}

/* 三个窗口按钮不再铺满整条标题栏：铺满时 hover 是一整块硬边色块，
   贴着窗口角会顶掉圆角。改成一排圆角小胶囊，和标签页同一套语言。 */
.win-controls {
  display: flex;
  align-items: center;
  gap: 2px;
  height: 100%;
  padding-right: 6px;
  flex: 0 0 auto;
}

.win-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 36px;
  height: 28px;
  border-radius: var(--r-sm);
  color: var(--c-text-secondary);
  transition:
    background var(--dur-fast) var(--ease),
    color var(--dur-fast) var(--ease);
}

/* 三个字形同一套描边：10×10 画布、1.1 线宽、圆头，
   比图标库自带的 12px 细线在 40px 标题栏里更立得住 */
.win-btn svg {
  width: 10px;
  height: 10px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.1;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.win-btn:hover {
  background: var(--c-hover-weak);
  color: var(--c-text-primary);
}
.win-btn:active {
  background: var(--c-inlay);
}

/* 关闭把红色收到胶囊里，比整格刷红干净，也不会压到窗口右上角。
   底色用 `--c-danger-solid` 而不是 `--c-danger`：后者在深色主题里是亮红（`#f85149`），
   压白字只有 2:1 对比度，白 X 会糊进红底 */
.win-close:hover {
  background: var(--c-danger-solid);
  color: #fff;
}
.win-close:active {
  background: color-mix(in srgb, var(--c-danger-solid) 86%, #000);
}
</style>
