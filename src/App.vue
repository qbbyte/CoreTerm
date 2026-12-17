<script setup lang="ts">
import { defineAsyncComponent, onMounted, onBeforeUnmount, ref, watch } from "vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listen } from "@tauri-apps/api/event";
import TitleBar from "./components/TitleBar.vue";
import ActivityBar from "./components/ActivityBar.vue";
import HostSidebar from "./components/HostSidebar.vue";
import TerminalPane from "./components/TerminalPane.vue";
import ToolPanel from "./components/ToolPanel.vue";
import StatusBar from "./components/StatusBar.vue";
import NewSessionDialog from "./components/NewSessionDialog.vue";
import AuthPromptDialog from "./components/AuthPromptDialog.vue";
// 转发面板本身就在工具面板的按需页签里，App 侧也走异步组件，避免把 28 KB 静态打进主包
const ForwardDialog = defineAsyncComponent(() => import("./components/sftp/ForwardDialog.vue"));

// 低频、体积大的弹窗走异步组件：拆出主包，首次打开时才加载对应分片。
// 新建会话（Ctrl+T）与 OTP / 2FA 弹窗要求零延迟，保持同步引入。
const SshConfigImportDialog = defineAsyncComponent(
  () => import("./components/SshConfigImportDialog.vue")
);
const SessionBundleDialog = defineAsyncComponent(
  () => import("./components/SessionBundleDialog.vue")
);
const SettingsDialog = defineAsyncComponent(() => import("./components/SettingsDialog.vue"));
// 命令面板（Ctrl+K）要一按就出，不等分片；它只依赖 store，体积很小
import CommandPalette from "./components/CommandPalette.vue";
import {
  store,
  loadSessions,
  restoreWorkspace,
  setupWorkspacePersist,
  initTransferEvents,
  initLogTailEvents,
  closeTab,
  cycleTab,
  focusSessionSearch,
  jumpTab,
  pruneSessionLogs,
  setTransferLimit,
  syncDesktopPreferences,
  autoResumeTransfers,
} from "./store";
import { pushLog } from "./stores/eventlog";
import type { AppNotice, AuthPrompt } from "./types";
import { applyLayout, readLayout, useResizer } from "./composables/useResizer";

const toolHandle = ref<HTMLElement | null>(null);
const treeHandle = ref<HTMLElement | null>(null);
/** 视口是否窄窗（≤1100）：这个宽度以下左列和工具面板都是浮层 */
const narrow = ref(window.innerWidth <= 1100);
/** 认证提问的监听句柄：退出时解绑 */
let unlistenAuth: UnlistenFn | null = null;
/** 应用级提示（目前是 ForwardAgent 失败）的监听句柄 */
let unlistenNotice: UnlistenFn | null = null;

/* 上限都给终端留 620：拖到终端放不下一行命令就没意义了 */
const { dragging: toolDragging } = useResizer(toolHandle, {
  axis: "x",
  cssVar: "--w-tool",
  min: 268,
  // 上限给到 780：规则表 / 日志宽一点更好读，用户自己想拉宽就让他拉
  max: () => Math.max(320, Math.min(780, window.innerWidth - 56 - 268 - 620)),
  invert: true,
  key: "tool",
});

/* 左列宽度：它贴着窗口左边，往右拖就是变宽，所以不 invert */
const { dragging: treeDragging } = useResizer(treeHandle, {
  axis: "x",
  cssVar: "--w-tree",
  min: 200,
  // 左列再宽也就 420：它是「结构 + 名字」，不是第二张文件表
  max: () => Math.max(240, Math.min(420, window.innerWidth - 56 - 268 - 460)),
  key: "tree",
});

/** 宽窗里收起面板后必须有入口再打开，Ctrl+J 和左侧导航都能唤出 */
function toggleTool() {
  store.ui.toolOpen = !store.ui.toolOpen;
}

/** 左列开关：Ctrl+Shift+B，或左侧导航的按钮 */
function toggleTree() {
  store.ui.treeOpen = !store.ui.treeOpen;
}

/**
 * 窄窗里两块浮层互斥。
 * 同时打开就是两层蒙版叠在终端上，谁也看不全；宽窗里它们是并列的列，本来就该共存，
 * 所以这个互斥只管窄窗。
 */
watch(
  () => store.ui.toolOpen,
  (open) => {
    if (open && narrow.value) store.ui.treeOpen = false;
  }
);
watch(
  () => store.ui.treeOpen,
  (open) => {
    if (open && narrow.value) store.ui.toolOpen = false;
  }
);

/**
 * 窄窗里切视图（主机库 / 终端 / 批量执行）时把左列浮层收掉。
 * 不收的话，点了导航还是只看得到盖在上面的那棵树，看不出切换有没有生效。
 */
watch(
  () => store.ui.workView,
  () => {
    if (narrow.value) store.ui.treeOpen = false;
  }
);

/** resize 防抖句柄 */
let resizeTimer = 0;

/**
 * 跨越 1100 断点时把浮层收掉。
 * 不这么做的话：1440 宽开着左列，窗口一缩到 1000，左列从「一列」变成浮层，
 * 直接盖在终端上，用户只会觉得界面坏了——这个判断以前只在 onMounted 做过一次。
 */
function onViewportResize() {
  window.clearTimeout(resizeTimer);
  resizeTimer = window.setTimeout(() => {
    const now = window.innerWidth <= 1100;
    if (now === narrow.value) return;
    narrow.value = now;
    if (now) {
      store.ui.toolOpen = false;
      store.ui.treeOpen = false;
    }
  }, 160);
}

/** 窄窗里左列是浮层：连着机器了就该让开，别挡着终端 */
function onTreeConnect() {
  if (narrow.value) store.ui.treeOpen = false;
}

function onKeydown(e: KeyboardEvent) {
  // Esc 只用来收起窄窗的浮层；没开浮层时不拦，留给终端里的 vim 之类
  if (e.key === "Escape") {
    if (narrow.value) {
      if (store.ui.toolOpen) {
        e.preventDefault();
        store.ui.toolOpen = false;
      } else if (store.ui.treeOpen) {
        e.preventDefault();
        store.ui.treeOpen = false;
      }
    }
    return;
  }
  // Alt+1..9 直达第 N 个标签（终端里这两个组合键已在 xterm 侧拦掉，不会发给远端）
  if (e.altKey && !e.ctrlKey && !e.metaKey && /^Digit[1-9]$/.test(e.code)) {
    e.preventDefault();
    jumpTab(Number(e.code.slice(5)) - 1);
    return;
  }
  if (!(e.ctrlKey || e.metaKey)) return;
  const k = e.key.toLowerCase();
  if (k === "k" && !e.shiftKey && !e.altKey) {
    // Ctrl/⌘+K：命令面板。输入框里按也认 —— 面板本身没有嵌套输入的场景
    e.preventDefault();
    store.ui.paletteOpen = !store.ui.paletteOpen;
    return;
  }
  if (e.key === "Tab") {
    e.preventDefault();
    cycleTab(e.shiftKey ? -1 : 1);
  } else if (k === "f" && e.shiftKey) {
    // Ctrl+Shift+F：左列开着就搜左列那棵树，收起时才跳到主机库（Ctrl+F 留给终端查找）
    e.preventDefault();
    focusSessionSearch();
  } else if (k === "t") {
    e.preventDefault();
    store.ui.editing = null;
    store.ui.newSessionOpen = true;
  } else if (k === "w") {
    e.preventDefault();
    if (store.activeTab) closeTab(store.activeTab);
  } else if (k === "j") {
    e.preventDefault();
    toggleTool();
  } else if (k === "b" && e.shiftKey) {
    // Ctrl+Shift+B：左列开关。不用 Ctrl+B —— readline / vim / tmux 都拿它当
    // 「往前一个字符」或分屏前缀，抢了会让人以为终端坏了
    e.preventDefault();
    toggleTree();
  }
}

onMounted(async () => {
  // 工作区恢复必须排在 loadSessions 之后：SSH 标签按会话 id 找回配置，
  // 会话还没读到时所有标签都会被判成「已删除」。
  await loadSessions();
  // 设了「最多保留 N 份」的话，启动时先按策略清一次上次留下的旧日志
  void pruneSessionLogs();
  restoreWorkspace();
  // 恢复完再挂持久化，否则恢复前那一瞬的空标签会把上次的记录冲掉
  setupWorkspacePersist();
  initTransferEvents();
  // 把上次保存的限速下发给后端（限速值是全局的，重启后也要继续生效）
  void setTransferLimit(store.ui.transferLimit);
  // 把托盘关闭行为与传输通知开关同步给 Rust 侧
  syncDesktopPreferences();
  // 工作区自动重连的会话陆续上线后，自动续传上次中断且已连上原会话的任务
  watch(
    () =>
      Object.values(store.conns)
        .map((c) => c.sessionId)
        .join("|"),
    () => {
      autoResumeTransfers();
    }
  );
  initLogTailEvents();
  // 窄窗默认收起左列与工具面板：1100 以下两者都是浮层，一进来就盖住终端没意义。
  // 用 Ctrl+Shift+B / Ctrl+J 或左侧导航随时能唤回来，所以不持久化这个判断。
  if (narrow.value) {
    store.ui.toolOpen = false;
    store.ui.treeOpen = false;
  }
  // 布局尺寸必须在 .grid-shell 挂上去之后再写
  applyLayout(readLayout(), {
    tool: "--w-tool",
    tree: "--w-tree",
    files: "--h-files",
  });
  window.addEventListener("keydown", onKeydown);
  window.addEventListener("resize", onViewportResize);
  // 认证提问由后端主动推送：不管从终端、分屏还是批量执行发起，都走同一个弹窗
  void listen<AuthPrompt>("auth:prompt", (e) => {
    store.authPrompt = e.payload;
  }).then((fn) => {
    unlistenAuth = fn;
  });
  // 后端推来的非致命异常：直接落到事件日志，不弹窗打断操作
  void listen<AppNotice>("app:notice", (e) => {
    pushLog(e.payload.level, e.payload.scope, e.payload.text);
  }).then((fn) => {
    unlistenNotice = fn;
  });
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("resize", onViewportResize);
  window.clearTimeout(resizeTimer);
  unlistenAuth?.();
  unlistenNotice?.();
});
</script>

<template>
  <div class="app-backdrop">
    <div
      class="grid-shell"
      :data-tool="store.ui.toolOpen ? 'on' : 'off'"
      :data-tree="store.ui.treeOpen ? 'on' : 'off'"
    >
      <TitleBar class="area-title" />
      <ActivityBar class="area-act" />
      <HostSidebar class="area-tree" @connect="onTreeConnect" />
      <TerminalPane class="area-work" />
      <ToolPanel class="area-tool" />
      <StatusBar class="area-status" />

      <!-- 窄窗浮层蒙版：点空白处收起。宽窗里两块是并列的列，不需要这层（v-if 已判过） -->
      <div
        v-if="narrow && store.ui.toolOpen"
        class="tool-scrim"
        @click="store.ui.toolOpen = false"
      ></div>
      <div
        v-if="narrow && store.ui.treeOpen"
        class="tree-scrim"
        @click="store.ui.treeOpen = false"
      ></div>

      <!-- 分隔条：绝对定位压在网格线上，不参与网格分布 -->
      <div
        ref="treeHandle"
        class="resizer resizer-col area-resizer-tree"
        :class="{ 'is-dragging': treeDragging }"
        title="拖动调整左列宽度，双击恢复默认"
      ></div>
      <div
        ref="toolHandle"
        class="resizer resizer-col area-resizer-tool"
        :class="{ 'is-dragging': toolDragging }"
        title="拖动调整工具面板宽度，双击恢复默认"
      ></div>
    </div>
    <NewSessionDialog />
    <SshConfigImportDialog />
    <SessionBundleDialog />
    <SettingsDialog />
    <!-- Ctrl+K：一个输入框找遍主机、标签、面板页签、动作与快捷命令 -->
    <CommandPalette />
    <!-- 转发页签里点「浮到独立窗口」：面板太窄时把规则表单放大来看 -->
    <ForwardDialog v-if="store.forwardOpen" />
    <!-- OTP / 2FA：服务端主动要的输入，层级压在其余弹窗之上 -->
    <AuthPromptDialog />
  </div>
</template>
