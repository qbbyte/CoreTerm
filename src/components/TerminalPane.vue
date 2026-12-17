<script setup lang="ts">
import { computed, ref } from "vue";
import HostsBoard from "./HostsBoard.vue";
import BatchBoard from "./BatchBoard.vue";
import WelcomeBoard from "./WelcomeBoard.vue";
import TerminalView from "./TerminalView.vue";
import { closeSplit, splitOf, splitPaneId, store, toggleSplit } from "../store";

const tabs = computed(() => store.tabs);
/** 当前标签的分屏方向；空表示没分屏 */
const splitDir = computed(() => splitOf(store.activeTab));
/** 工作区此刻显示终端、主机库还是批量执行页；切走时终端只是藏起来，连接不断 */
const showTerm = computed(() => store.ui.workView === "terminal" && tabs.value.length > 0);
/**
 * 主机库只在自己这一页出现（主动点「主机库」或 `Ctrl+Shift+F` 进来）。
 * 终端的空状态改成轻量的欢迎页 —— 左列已经有会话树了，再在中间铺一张带分组树的
 * 宽表，同一屏会出现两棵树，用户还得先分辨它们是不是一回事。
 * 注意不能再写成 `|| !tabs.length`：那会把批量执行页也一起顶掉。
 */
const showHosts = computed(() => store.ui.workView === "hosts");
/** 停在终端视图但一个标签都没有：给欢迎页，不是空白也不是主机库 */
const showWelcome = computed(() => store.ui.workView === "terminal" && !tabs.value.length);
const showBatch = computed(() => store.ui.workView === "batch");

const gridRef = ref<HTMLElement | null>(null);
/** 第一块占多少，0.5 即对半；拖分隔条时改它 */
const first = ref(0.5);
const dragging = ref(false);

/** 减掉的 2px 是分隔条 5px 里压进第一块的那部分，保证两块加起来不超出容器 */
const mainStyle = computed(() =>
  splitDir.value ? { flex: `0 0 calc(${(first.value * 100).toFixed(2)}% - 2px)` } : undefined
);

function dragStart(e: PointerEvent) {
  dragging.value = true;
  (e.target as HTMLElement).setPointerCapture(e.pointerId);
  document.body.classList.add(splitDir.value === "col" ? "is-row-resizing" : "is-col-resizing");
}

/** 上下分屏看纵向比例，左右分屏看横向，钳在 0.2~0.8 之间留最少 5 行 / 40 列 */
function dragMove(e: PointerEvent) {
  if (!dragging.value) return;
  const box = gridRef.value?.getBoundingClientRect();
  if (!box) return;
  const pct =
    splitDir.value === "col"
      ? (e.clientY - box.top) / box.height
      : (e.clientX - box.left) / box.width;
  first.value = Math.min(0.8, Math.max(0.2, pct));
}

function dragEnd() {
  if (!dragging.value) return;
  dragging.value = false;
  document.body.classList.remove("is-col-resizing", "is-row-resizing");
}
</script>

<template>
  <section class="panel work">
    <div ref="gridRef" class="work-grid" :class="splitDir ? `split-${splitDir}` : 'single'">
      <!-- 每个标签一份独立终端与独立 SSH 会话，切换只改可见性 -->
      <div class="work-cell" :style="mainStyle">
        <TerminalView
          v-for="t in tabs"
          :key="t.id"
          v-show="showTerm && t.id === store.activeTab"
          class="term-layer"
          :tab-id="t.id"
          :active="showTerm && t.id === store.activeTab"
          @split="(dir) => toggleSplit(t.id, dir)"
        />

        <!-- 没有标签、主动切到主机库、或进了批量执行页时，终端让位 -->
        <HostsBoard v-if="showHosts" class="board-layer" />
        <WelcomeBoard v-else-if="showWelcome" class="board-layer" />
        <BatchBoard v-else-if="showBatch" class="board-layer" />
      </div>

      <!-- 分隔条：只改第一块的 flex-basis，两块合计仍是 100%，不会挤爆容器 -->
      <div
        v-if="splitDir"
        class="split-resizer"
        :class="{ 'is-dragging': dragging }"
        title="拖动调整两块的比例"
        @pointerdown="dragStart"
        @pointermove="dragMove"
        @pointerup="dragEnd"
        @pointercancel="dragEnd"
      ></div>

      <!-- 分屏块：复用所属标签的会话配置，但从一条空连接开始，可单独连别的主机。
           按标签分别渲染、用 v-show 切换，切标签时连接不会断。 -->
      <div
        v-for="(_dir, tabId) in store.splits"
        :key="`split-${tabId}`"
        v-show="showTerm && tabId === store.activeTab"
        class="work-cell"
      >
        <TerminalView
          :key="splitPaneId(tabId)"
          class="term-layer"
          :tab-id="splitPaneId(tabId)"
          :meta-id="tabId"
          :active="showTerm && tabId === store.activeTab"
          split
          @close-split="closeSplit(tabId)"
        />
      </div>
    </div>
  </section>
</template>

<style scoped>
.work {
  position: relative;
  min-width: 0;
  overflow: hidden;
}
.work-grid {
  position: absolute;
  inset: 0;
  display: flex;
  min-width: 0;
  min-height: 0;
}
.work-cell {
  position: relative;
  flex: 1 1 0;
  min-width: 0;
  min-height: 0;
}

/* 压在两条 cell 的接缝上，视觉上就是那条 1px 分界线本身 */
.split-resizer {
  position: relative;
  z-index: 6;
  flex: 0 0 5px;
  margin-left: -3px;
  cursor: col-resize;
  touch-action: none;
}
.split-resizer::after {
  content: "";
  position: absolute;
  inset: 0;
  margin: auto;
  width: 1px;
  height: 100%;
  border-radius: 2px;
  background: var(--c-accent);
  opacity: 0;
  transition: opacity var(--dur-fast) var(--ease);
}
.split-resizer:hover::after,
.split-resizer.is-dragging::after {
  opacity: 0.55;
}
.split-col .split-resizer {
  flex-basis: 5px;
  margin: -3px 0 0;
  cursor: row-resize;
}
.split-col .split-resizer::after {
  width: 100%;
  height: 1px;
}
.work-cell + .work-cell {
  border-left: 1px solid var(--c-border-subtle);
}
.split-row {
  flex-direction: row;
}
.split-col {
  flex-direction: column;
}
.split-col .work-cell + .work-cell {
  border-left: 0;
  border-top: 1px solid var(--c-border-subtle);
}
/* 中间隔着分隔条，相邻选择器断了，分界线改由后一块自己画 */
.split-row > .work-cell:last-child {
  border-left: 1px solid var(--c-border-subtle);
}
.split-col > .work-cell:last-child {
  border-left: 0;
  border-top: 1px solid var(--c-border-subtle);
}
.term-layer {
  position: absolute;
  inset: 0;
}
.board-layer {
  position: absolute;
  inset: 0;
}
</style>
