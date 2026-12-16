<script setup lang="ts">
/**
 * 左侧 56px 图标导航。
 *
 * 会话列表已经并进「主机库」页面，所以这里只剩"切视图"和"切工具面板"两类动作，
 * 不再是图标 + 文字的长列表。
 */

import { computed, markRaw } from "vue";
import {
  Server,
  SquareTerminal,
  FolderTree,
  Gauge,
  ArrowRightLeft,
  ArrowDownUp,
  Network,
  ScrollText,
  Settings,
  FileDown,
  ListChecks,
} from "lucide-vue-next";
import { store } from "../store";

const views = [
  { key: "hosts", label: "主机库", icon: markRaw(Server) },
  { key: "terminal", label: "终端", icon: markRaw(SquareTerminal) },
  { key: "batch", label: "批量执行", icon: markRaw(ListChecks) },
] as const;

const tools = [
  { key: "files", label: "文件", icon: markRaw(FolderTree) },
  { key: "sys", label: "监控", icon: markRaw(Gauge) },
  { key: "forward", label: "转发", icon: markRaw(ArrowRightLeft) },
  { key: "transfer", label: "传输", icon: markRaw(ArrowDownUp) },
  { key: "ports", label: "端口", icon: markRaw(Network) },
  { key: "log", label: "日志", icon: markRaw(ScrollText) },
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
  const tab = key as "files" | "sys" | "forward" | "transfer" | "ports" | "log";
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
    <button
      v-for="it in views"
      :key="it.key"
      class="act-btn"
      :class="{ on: viewOn(it.key) }"
      :title="it.label"
      @click="openView(it.key)"
    >
      <component :is="it.icon" :size="17" :stroke-width="1.5" />
    </button>

    <span class="rail-sep"></span>

    <button
      v-for="it in tools"
      :key="it.key"
      class="act-btn"
      :class="{ on: toolOn(it.key) }"
      :title="it.label"
      @click="openTool(it.key)"
    >
      <component :is="it.icon" :size="17" :stroke-width="1.5" />
    </button>

    <span class="grow"></span>

    <button
      class="act-btn"
      title="从 ~/.ssh/config 导入会话"
      @click="store.ui.sshImportOpen = true"
    >
      <FileDown :size="17" :stroke-width="1.5" />
    </button>
    <button class="act-btn" title="设置与信息" @click="store.ui.settingsOpen = true">
      <Settings :size="17" :stroke-width="1.5" />
    </button>
  </aside>
</template>

<style scoped>
/* 类名不能再叫 .activity-bar：UnoCSS 里有同名 shortcut，会把宽度写死。
   宽度统一交给 grid 的 --w-activitybar。 */
.nav-rail {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  padding: var(--s-2) 0;
  border-right: 1px solid var(--c-border-subtle);
  overflow: hidden;
}

.act-btn {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 36px;
  height: 36px;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
  transition:
    background var(--dur-fast) var(--ease),
    color var(--dur-fast) var(--ease);
}
.act-btn:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

/* 选中态：浅蓝底 + 左侧 2px 竖条，与终端工具栏的高亮区分开 */
.on {
  background: var(--c-accent-soft);
  color: var(--c-accent);
}
.on::before {
  content: "";
  position: absolute;
  left: -10px;
  top: 8px;
  bottom: 8px;
  width: 2px;
  border-radius: 1px;
  background: var(--c-accent);
}

.rail-sep {
  width: 20px;
  height: 1px;
  margin: 4px 0;
  background: var(--c-border-subtle);
  flex: 0 0 auto;
}
</style>
