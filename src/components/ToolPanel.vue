<script setup lang="ts">
/**
 * 右侧工具面板：监控 / 转发 / 服务日志 / 传输 / 网络 / 日志 共用一列。
 *
 * 文件（SFTP）不在这一列了：它挪到了左列下半区（见 HostSidebar），
 * 挨着会话树，切机器时文件区跟着换，不用再来回切页签。
 * 这里剩下的都是「一眼看状态」的页：面板窄一点也不影响读，四列的规则表
 * 实在塞不下时，页签右上角可以把它浮成独立窗口。
 */

import { computed, defineAsyncComponent, markRaw } from "vue";
import {
  ArrowDownUp,
  ArrowRightLeft,
  Boxes,
  ChevronRight,
  FileClock,
  Gauge,
  Network,
  ScrollText,
  Stethoscope,
} from "lucide-vue-next";

import { store } from "../store";
// 非默认页签按需加载：默认只打进「监控」页，其余页签首次切入时才拉分片
const PortPanel = defineAsyncComponent(() => import("./ports/PortPanel.vue"));
const CheckupPanel = defineAsyncComponent(() => import("./checkup/CheckupPanel.vue"));
const DockerPanel = defineAsyncComponent(() => import("./docker/DockerPanel.vue"));
const ForwardDialog = defineAsyncComponent(() => import("./sftp/ForwardDialog.vue"));
const SysPanel = defineAsyncComponent(() => import("./sys/SysPanel.vue"));
const TransferDrawer = defineAsyncComponent(() => import("./TransferDrawer.vue"));
const LogPanel = defineAsyncComponent(() => import("./logs/LogPanel.vue"));
const ServerLogPanel = defineAsyncComponent(() => import("./logs/ServerLogPanel.vue"));

const tab = computed(() => store.ui.toolTab);

/**
 * 活动标签是「进容器」的会话时，这一列整块换成一句说明。
 *
 * 这一列的每一页读的都是**宿主机**（CPU / 端口 / 防火墙 / 容器列表），
 * 在容器标签上照常显示会被当成容器自己的数据，比空着更糟。
 * 要看得切回宿主机会话的标签 —— 那里数据一直都在。
 */
const inContainer = computed(() => store.containerSessions.some((s) => s.id === store.activeTab));
const containerName = computed(
  () => store.containerSessions.find((s) => s.id === store.activeTab)?.name ?? ""
);

/**
 * 监控 / 转发 是常看的，排在前面；服务日志、日志、传输、网络在后。
 * 每页带一个图标，面板被拖窄时文字换成图标 —— 六个中文页签在 280px 里
 * 只能靠横向滚动，图标则一屏放得下，腾出的空间都留给内容。
 */
const tabs = [
  { key: "sys", label: "监控", icon: markRaw(Gauge) },
  { key: "checkup", label: "体检", icon: markRaw(Stethoscope) },
  { key: "docker", label: "容器", icon: markRaw(Boxes) },
  { key: "forward", label: "转发", icon: markRaw(ArrowRightLeft) },
  { key: "svclog", label: "服务日志", icon: markRaw(FileClock) },
  { key: "log", label: "日志", icon: markRaw(ScrollText) },
  { key: "transfer", label: "传输", icon: markRaw(ArrowDownUp) },
  { key: "ports", label: "网络", icon: markRaw(Network) },
] as const;

const running = computed(() => store.transfers.filter((t) => t.status === "running").length);
const forwarding = computed(() => store.forwards.length);

/** ←/→ 在页签间切换并跟着焦点走，Home / End 到首尾 */
function onTabsKey(e: KeyboardEvent) {
  const i = tabs.findIndex((t) => t.key === tab.value);
  if (i < 0) return;
  const next =
    e.key === "ArrowRight"
      ? (i + 1) % tabs.length
      : e.key === "ArrowLeft"
        ? (i - 1 + tabs.length) % tabs.length
        : e.key === "Home"
          ? 0
          : e.key === "End"
            ? tabs.length - 1
            : -1;
  if (next < 0) return;
  e.preventDefault();
  store.ui.toolTab = tabs[next].key;
  (e.currentTarget as HTMLElement | null)
    ?.querySelectorAll<HTMLButtonElement>(".tab")
    .item(next)
    ?.focus();
}
</script>

<template>
  <section class="panel tool">
    <div class="tool-tabs" role="tablist" @keydown="onTabsKey">
      <button
        v-for="t in tabs"
        :key="t.key"
        class="tab"
        :class="{ on: tab === t.key }"
        role="tab"
        :aria-selected="tab === t.key"
        :title="t.label"
        :aria-label="t.label"
        @click="store.ui.toolTab = t.key"
      >
        <component :is="t.icon" class="tab-icon" :size="15" :stroke-width="1.5" />
        <span class="tab-label">{{ t.label }}</span>
        <span v-if="t.key === 'transfer' && running" class="badge tabular">{{ running }}</span>
        <span v-else-if="t.key === 'forward' && forwarding" class="badge tabular">{{
          forwarding
        }}</span>
      </button>
      <span class="grow"></span>
      <button class="fold" title="收起面板（Ctrl+J）" @click="store.ui.toolOpen = false">
        <ChevronRight :size="13" :stroke-width="1.5" />
      </button>
    </div>

    <!-- 容器标签：这一列全是宿主机的数据，换成一句说明而不是照常显示 -->
    <div v-if="inContainer" class="tool-body ctn-note">
      <p class="ctn-title">这是容器 {{ containerName }} 的终端</p>
      <p class="ctn-sub">
        监控、端口、防火墙、体检、容器列表读的都是宿主机 —— 在这儿显示会被当成容器自己的数据，
        所以先收起来。切回宿主机会话的标签就能看。
      </p>
    </div>
    <SysPanel v-else-if="tab === 'sys'" class="tool-body" />
    <CheckupPanel v-else-if="tab === 'checkup'" class="tool-body" />
    <DockerPanel v-else-if="tab === 'docker'" class="tool-body" />
    <ForwardDialog v-else-if="tab === 'forward'" class="tool-body" embedded />
    <ServerLogPanel v-else-if="tab === 'svclog'" class="tool-body" />
    <LogPanel v-else-if="tab === 'log'" class="tool-body" />
    <TransferDrawer v-else-if="tab === 'transfer'" class="tool-body" embedded />
    <PortPanel v-else class="tool-body" />
  </section>
</template>

<style scoped>
.tool {
  min-width: 0;
  /* 六页签 + 窄面板：让溢出留在面板里，不要顶到窗口外面 */
  overflow: hidden;
  /* 圆角与描边交给外层 .area-tool 卡片，这里不再自己画左边线 */
  container-type: inline-size;
  container-name: toolpanel;
}

.tool-tabs {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: 0 0 auto;
  height: 38px;
  padding: 0 8px;
  border-bottom: 1px solid var(--c-border-subtle);
  overflow-x: auto;
  scrollbar-width: none;
}
.tool-tabs::-webkit-scrollbar {
  display: none;
}

.tab {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  position: relative;
  height: 26px;
  padding: 0 9px;
  border-radius: var(--r-sm);
  font-size: var(--fs-11);
  white-space: nowrap;
  color: var(--c-text-tertiary);
  transition:
    background var(--dur-fast) var(--ease),
    color var(--dur-fast) var(--ease);
}
.tab:hover {
  color: var(--c-text-primary);
  background: var(--c-bg-hover);
}

/* 图标默认不出现：宽面板保持设计稿那种纯文字页签 */
.tab-icon {
  display: none;
  flex: 0 0 auto;
}
.tab-label {
  display: inline-block;
}

/* 选中态用圆角胶囊，比下划线更接近 VS Code 页签的手感 */
.on,
.on:hover {
  color: var(--c-accent);
  background: var(--c-accent-soft);
}

.badge {
  height: 14px;
  min-width: 14px;
  padding: 0 4px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 7px;
  background: var(--c-accent-soft);
  color: var(--c-accent);
  font-size: 10px;
  line-height: 1;
}

.fold {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.fold:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

/* 四个页面高度撑满、内部各自滚动；类名不叫 .pane，避开终端的绝对定位命名空间 */
.tool-body {
  flex: 1 1 auto;
  min-height: 0;
  border: 0;
}

/* 容器标签的说明块：占满内容区、居中偏上，读起来像一句提示而不是一个空白页 */
.ctn-note {
  padding: var(--s-4, 16px) var(--s-3);
}
.ctn-title {
  margin: 0 0 6px;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.ctn-sub {
  margin: 0;
  font-size: var(--fs-11);
  line-height: 1.65;
  color: var(--c-text-tertiary);
}

/* 窄面板（约 460px 以下）：文字换图标，badge 挪到右上角当角标。
   页签到 8 个后一行放不下（30px × 8 + 间距），改成换行 —— 横向滚动条是隐藏的，
   靠滚动才能看到最后一个页签等于「容器」这一页找不到。 */
@container toolpanel (max-width: 460px) {
  .tool-tabs {
    flex-wrap: wrap;
    height: auto;
    min-height: 38px;
    padding: 5px 8px;
    overflow-x: visible;
  }
  .tab {
    justify-content: center;
    width: 30px;
    padding: 0;
    gap: 0;
  }
  .tab-label {
    display: none;
  }
  .tab-icon {
    display: block;
  }
  .on::after {
    left: 4px;
    right: 4px;
  }
  .badge {
    position: absolute;
    top: 2px;
    right: 0;
    height: 11px;
    min-width: 11px;
    padding: 0 3px;
    font-size: 9px;
    border-radius: 6px;
    line-height: 11px;
  }
}
</style>
