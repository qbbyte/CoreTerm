<script setup lang="ts">
/**
 * 左侧 68px 图标 + 文字的导航栏（980px 以下回落成 56px 图标条）。
 *
 * 会话列表并进左列（HostSidebar 的会话树）与「主机库」页面之后，这里只剩三类动作：
 * 开关左列、切视图、切工具面板。文件（SFTP）已经是左列下半区的一部分，
 * 不再单独占一个图标 —— 同一个东西给两个入口，只会让人怀疑它们不是一回事。
 *
 * 三种「亮着」刻意画成三种形状，别让它们长得一样：
 *   视图（当前页）  实心浅蓝底 + 左侧竖条 —— 「你在这」
 *   工具（面板开着）只有左侧竖条，无底色     —— 「这组里有一项开着」
 *   左列开关       只把图标转成品牌色，无底无条 —— 它是开关，不是位置
 */

import { computed, markRaw } from "vue";
import {
  Server,
  SquareTerminal,
  PanelLeft,
  Gauge,
  Waypoints,
  ArrowDownUp,
  Plug,
  ScrollText,
  Settings,
  FileDown,
  ListChecks,
} from "lucide-vue-next";
import { store } from "../store";

const views = [
  { key: "hosts", label: "主机库", short: "主机库", icon: markRaw(Server) },
  { key: "terminal", label: "终端", short: "终端", icon: markRaw(SquareTerminal) },
  { key: "batch", label: "批量执行", short: "批量", icon: markRaw(ListChecks) },
] as const;

/* 转发用 Waypoints（拐几道弯的路径），网络用 Plug（端口）——
   原来 转发 = ArrowRightLeft、传输 = ArrowDownUp，两个都是两枚反向箭头，
   缩到 17px 只差 90°，扫一眼分不出来。 */
const tools = [
  { key: "sys", label: "监控", short: "监控", icon: markRaw(Gauge) },
  { key: "forward", label: "转发", short: "转发", icon: markRaw(Waypoints) },
  { key: "transfer", label: "传输", short: "传输", icon: markRaw(ArrowDownUp) },
  { key: "ports", label: "网络", short: "网络", icon: markRaw(Plug) },
  { key: "log", label: "日志", short: "日志", icon: markRaw(ScrollText) },
];

/** 视图项：主机库 / 批量执行在有标签时也能进，回头再点终端切回来 */
const viewOn = computed(() => (key: string) => store.ui.workView === key);

const toolOn = computed(() => (key: string) => store.ui.toolOpen && store.ui.toolTab === key);

function openView(key: "hosts" | "terminal" | "batch") {
  // 不在这里改写成别的视图：点哪个就停在哪个，高亮如实反映当前位置。
  // 没有标签时「终端」显示的是主机库那套空状态，但按钮高亮仍停在「终端」，
  // 否则点了等于什么都没发生。
  store.ui.workView = key;
}

function openTool(key: string) {
  const tab = key as "sys" | "forward" | "transfer" | "ports" | "log";
  // 已经停在同一页时再点一次就收起；换页则切过去并展开
  if (store.ui.toolOpen && store.ui.toolTab === tab) {
    store.ui.toolOpen = false;
  } else {
    store.ui.toolTab = tab;
    store.ui.toolOpen = true;
  }
}
</script>

<template>
  <aside class="nav-rail glass-pane-left">
    <!-- 左列开关：宽窗里它就是「收起 / 展开」，窄窗里它还是左列浮层的入口 -->
    <button
      class="act-btn toggle"
      :class="{ lit: store.ui.treeOpen }"
      :aria-label="store.ui.treeOpen ? '收起左列' : '展开左列'"
      :aria-pressed="store.ui.treeOpen"
      :title="store.ui.treeOpen ? '收起左列（Ctrl+Shift+B）' : '展开左列（Ctrl+Shift+B）'"
      @click="store.ui.treeOpen = !store.ui.treeOpen"
    >
      <PanelLeft :size="17" :stroke-width="1.5" />
      <span class="lbl">左列</span>
    </button>

    <span class="rail-sep"></span>

    <button
      v-for="it in views"
      :key="it.key"
      class="act-btn"
      :class="{ on: viewOn(it.key) }"
      :aria-label="it.label"
      :aria-current="viewOn(it.key) ? 'page' : undefined"
      :title="it.label"
      @click="openView(it.key)"
    >
      <component :is="it.icon" :size="17" :stroke-width="1.5" />
      <span class="lbl">{{ it.short }}</span>
    </button>

    <span class="rail-sep"></span>

    <button
      v-for="it in tools"
      :key="it.key"
      class="act-btn"
      :class="{ bar: toolOn(it.key) }"
      :aria-label="`${it.label}面板`"
      :aria-pressed="toolOn(it.key)"
      :title="it.label"
      @click="openTool(it.key)"
    >
      <component :is="it.icon" :size="17" :stroke-width="1.5" />
      <span class="lbl">{{ it.short }}</span>
    </button>

    <span class="grow"></span>

    <button
      class="act-btn"
      aria-label="从 ~/.ssh/config 导入会话"
      title="从 ~/.ssh/config 导入会话"
      @click="store.ui.sshImportOpen = true"
    >
      <FileDown :size="17" :stroke-width="1.5" />
      <span class="lbl">导入</span>
    </button>
    <button
      class="act-btn"
      aria-label="设置与信息"
      title="设置与信息"
      @click="store.ui.settingsOpen = true"
    >
      <Settings :size="17" :stroke-width="1.5" />
      <span class="lbl">设置</span>
    </button>
  </aside>
</template>

<style scoped>
/* 类名不能再叫 .activity-bar：UnoCSS 里有同名 shortcut，会把宽度写死。
   宽度统一交给 grid 的 --w-activitybar（68px，980px 以下回到 56px）。 */
.nav-rail {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 1px;
  padding: var(--s-2) 0;
  border-right: 1px solid var(--c-border-subtle);
  overflow: hidden;
}

.act-btn {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  flex: 0 0 auto;
  width: 56px;
  height: 44px;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
  transition:
    background var(--dur-fast) var(--ease),
    color var(--dur-fast) var(--ease);
}
.act-btn .lbl {
  font-size: 11px;
  line-height: 1;
  letter-spacing: 0.2px;
  white-space: nowrap;
}

.act-btn:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

/* ① 当前视图：实心底 + 竖条 */
.act-btn.on {
  background: var(--c-accent-soft);
  color: var(--c-accent);
}
.act-btn.on:hover {
  background: var(--c-accent-soft);
}

/* ② 工具面板开着：只有竖条，底色留给「当前页」 */
.act-btn.bar {
  color: var(--c-accent);
}

.act-btn.on::before,
.act-btn.bar::before {
  content: "";
  position: absolute;
  left: -3px;
  top: 10px;
  bottom: 10px;
  width: 3px;
  border-radius: 2px;
  background: var(--c-accent);
}
/* 竖条只说明「这一组里有一项开着」，不跟当前页抢同一档重量 */
.act-btn.bar::before {
  opacity: 0.45;
}

/* ③ 左列开关：只转色，不加底也不加条 */
.act-btn.lit {
  color: var(--c-accent);
}

.rail-sep {
  width: 32px;
  height: 1px;
  margin: 5px 0;
  background: var(--c-border-subtle);
  flex: 0 0 auto;
}

/* 高度吃紧时把每一项压矮一档（11 项 × 44px 在 700 以下的窗口里会顶到设置按钮） */
@media (max-height: 700px) {
  .act-btn {
    height: 38px;
    gap: 2px;
  }
  .rail-sep {
    margin: 3px 0;
  }
}

/* 窄窗回落成图标条：只有图标、没有文字，宽度由 tokens 的 980px 断点收回 56px */
@media (max-width: 980px) {
  .act-btn {
    width: 36px;
    height: 36px;
    gap: 0;
  }
  .act-btn .lbl {
    display: none;
  }
}
</style>
