<script setup lang="ts">
/**
 * 命令面板（Ctrl+K）：一个输入框找遍全应用。
 *
 * 为什么要有：主机几十台之后，「跳一台机器」变成了「先看左树、翻分组、点行」
 * 三步动作；切标签、换工具页签、跑常用命令同样是翻菜单。这里把这几类目标
 * 塞进同一个输入框 —— 输入即筛、↑↓ 选、Enter 走，手不用离开键盘。
 *
 * 只列**能执行的事**，不放设置项之类需要填表的东西：面板的职责是「去那里」，
 * 不是替代弹窗表单（真要改配置就 Enter 打开那个弹窗）。
 *
 * 主机不会自动连：只有当会话已经能自认证（agent / 有私钥 / 存过密码）时才
 * 顺带请求自动连接，其余照旧落在密码框 —— 跟左树点一下的语义一致，
 * 不会在用户只想切过去看看时弹一次认证失败。
 */

import { computed, nextTick, ref, watch } from "vue";
import type { Component } from "vue";
import {
  AppWindow,
  Command,
  FileInput,
  ListChecks,
  PanelRight,
  Server,
  Settings,
  SquareTerminal,
  SunMoon,
} from "lucide-vue-next";

import ModalDialog from "./common/ModalDialog.vue";
import {
  closeTab,
  focusActiveTerminal,
  focusHostSearch,
  insertToTerminal,
  openSession,
  requestAutoConnect,
  selectTab,
  setUiTheme,
  store,
} from "../store";
import type { SessionMeta } from "../types";
import { groupPalette, rankPalette } from "../utils/palette";

interface Item {
  /** 唯一键：同一台主机可能既在「主机」里又在「标签」里 */
  key: string;
  group: string;
  title: string;
  sub: string;
  icon: Component;
  /** 右侧的快捷键提示 */
  hint?: string;
  run: () => void;
}

const q = ref("");
const active = ref(0);
const inputEl = ref<HTMLInputElement | null>(null);
const listEl = ref<HTMLElement | null>(null);

/** 不输入时只列这么多主机：屏幕装得下，也逼着用搜索定位 */
const HOST_IDLE = 8;

/** 面板页签：与 ToolPanel 的顺序和文案保持一致 */
const PANEL_TABS: { key: string; label: string }[] = [
  { key: "sys", label: "监控" },
  { key: "checkup", label: "体检" },
  { key: "docker", label: "容器" },
  { key: "forward", label: "转发" },
  { key: "svclog", label: "服务日志" },
  { key: "log", label: "日志" },
  { key: "transfer", label: "传输" },
  { key: "ports", label: "网络" },
];

/** 主机能不能自认证：与工作区恢复那条判断同口径 */
function canAuto(meta: SessionMeta): boolean {
  const auth = meta.authType ?? "password";
  if (auth === "agent") return true;
  if (auth === "key") return Boolean(meta.keyPath);
  return Boolean(meta.savePassword);
}

/** 打开一台主机：能自认证就顺手连上，不能就落在密码框 */
function openHost(meta: SessionMeta) {
  if (canAuto(meta)) requestAutoConnect(meta.id);
  openSession(meta);
}

const hostItems = computed<Item[]>(() => {
  const all = [...store.sessions].sort((a, b) => {
    // 星标压在未标前面，其余按分组 + 名字，跟主机库的顺序观感一致
    if (!!a.starred !== !!b.starred) return a.starred ? -1 : 1;
    const ga = a.group ?? "";
    const gb = b.group ?? "";
    if (ga !== gb) return ga.localeCompare(gb, "zh");
    return a.name.localeCompare(b.name, "zh");
  });
  return all.map((s) => ({
    key: `host:${s.id}`,
    group: "主机",
    title: s.name,
    sub: `${s.user ? `${s.user}@` : ""}${s.host}${s.group ? ` · ${s.group}` : ""}`,
    icon: Server,
    run: () => openHost(s),
  }));
});

const tabItems = computed<Item[]>(() =>
  store.tabs.map((t) => ({
    key: `tab:${t.id}`,
    group: "标签",
    title: t.name,
    sub: t.status === "online" ? "已连接" : t.status === "connecting" ? "连接中" : "未连接",
    icon: AppWindow,
    run: () => {
      store.ui.workView = "terminal";
      selectTab(t.id);
    },
  }))
);

const panelItems = computed<Item[]>(() =>
  PANEL_TABS.map((t) => ({
    key: `panel:${t.key}`,
    group: "面板",
    title: `工具面板 · ${t.label}`,
    sub: "切到这一页",
    icon: PanelRight,
    run: () => {
      store.ui.toolTab = t.key as typeof store.ui.toolTab;
      store.ui.toolOpen = true;
    },
  }))
);

const actionItems = computed<Item[]>(() => {
  const items: Item[] = [
    {
      key: "act:new",
      group: "动作",
      title: "新建会话",
      sub: "填地址、分组与认证方式",
      icon: SquareTerminal,
      hint: "Ctrl+T",
      run: () => {
        store.ui.editing = null;
        store.ui.newSessionOpen = true;
      },
    },
    {
      key: "act:hosts",
      group: "动作",
      title: "打开主机库",
      sub: "分组表格、工作集、会话包都在那一页",
      icon: ListChecks,
      run: () => {
        store.ui.workView = "hosts";
      },
    },
    {
      key: "act:host-search",
      group: "动作",
      title: "搜索主机",
      sub: "切到主机库并聚焦搜索框",
      icon: Server,
      hint: "Ctrl+Shift+F",
      run: () => focusHostSearch(),
    },
    {
      key: "act:settings",
      group: "动作",
      title: "设置",
      sub: "外观、字体、登录脚本、数据与传输",
      icon: Settings,
      run: () => {
        store.ui.settingsOpen = true;
      },
    },
    {
      key: "act:import",
      group: "动作",
      title: "从 ~/.ssh/config 导入",
      sub: "把本机已有的主机一次读进来",
      icon: FileInput,
      run: () => {
        store.ui.sshImportOpen = true;
      },
    },
    {
      key: "act:theme",
      group: "动作",
      title: store.ui.uiTheme === "dark" ? "切到浅色主题" : "切到深色主题",
      sub: "只换界面配色，终端配色在设置里单独调",
      icon: SunMoon,
      run: () => setUiTheme(store.ui.uiTheme === "dark" ? "light" : "dark"),
    },
    {
      key: "act:tool",
      group: "动作",
      title: store.ui.toolOpen ? "收起工具面板" : "展开工具面板",
      sub: "右侧那一列（监控 / 容器 / 网络 …）",
      icon: PanelRight,
      hint: "Ctrl+J",
      run: () => {
        store.ui.toolOpen = !store.ui.toolOpen;
      },
    },
    {
      key: "act:tree",
      group: "动作",
      title: store.ui.treeOpen ? "收起左列" : "展开左列",
      sub: "会话树与文件区",
      icon: PanelRight,
      hint: "Ctrl+Shift+B",
      run: () => {
        store.ui.treeOpen = !store.ui.treeOpen;
      },
    },
  ];
  if (store.activeTab) {
    items.push({
      key: "act:close",
      group: "动作",
      title: "关闭当前标签",
      sub: store.tabs.find((t) => t.id === store.activeTab)?.name ?? "",
      icon: SquareTerminal,
      hint: "Ctrl+W",
      run: () => closeTab(store.activeTab),
    });
  }
  return items;
});

/** 快捷命令：插到活动终端的提示符后面，不自动回车（和面板里点一下一致） */
const snippetItems = computed<Item[]>(() =>
  store.ui.snippets.map((s) => ({
    key: `snippet:${s.id}`,
    group: "快捷命令",
    title: s.name,
    sub: s.command,
    icon: Command,
    run: () => {
      insertToTerminal(s.command);
      // 面板关掉会把焦点还给打开前的元素，这里再要一次终端焦点
      requestAnimationFrame(() => focusActiveTerminal());
    },
  }))
);

const allItems = computed<Item[]>(() => [
  ...actionItems.value,
  ...hostItems.value,
  ...tabItems.value,
  ...panelItems.value,
  ...snippetItems.value,
]);

const results = computed<Item[]>(() => {
  const key = q.value.trim();
  if (!key) {
    // 空查询：动作优先，主机只给前几台（通常是刚连过的那些）
    return [...actionItems.value, ...hostItems.value.slice(0, HOST_IDLE), ...tabItems.value];
  }
  // 评分 / 主机限流在 utils/palette 里，规则有单测
  return rankPalette(allItems.value, key);
});

/** 分组标题：只在分组第一次出现时显示（相邻同组合并成一段） */
const grouped = computed(() =>
  groupPalette(results.value).map((run) => ({
    group: run.group,
    items: results.value.slice(run.start, run.start + run.count).map((item, i) => ({
      item,
      index: run.start + i,
    })),
  }))
);

/** 空查询时没列出来的主机数量：只作提示，不做成可点行（点了也没动作） */
const hiddenHosts = computed(() => {
  if (q.value.trim()) return 0;
  return Math.max(0, hostItems.value.length - HOST_IDLE);
});

function clampActive() {
  if (active.value >= results.value.length) active.value = Math.max(0, results.value.length - 1);
}

watch(q, () => {
  active.value = 0;
  clampActive();
});

function move(step: number) {
  const n = results.value.length;
  if (!n) return;
  active.value = (active.value + step + n) % n;
  void nextTick(() => {
    listEl.value
      ?.querySelector<HTMLElement>(`[data-idx="${active.value}"]`)
      ?.scrollIntoView({ block: "nearest" });
  });
}

function runAt(index: number) {
  const item = results.value[index];
  if (!item) return;
  store.ui.paletteOpen = false;
  item.run();
}

function onEnter(e: KeyboardEvent) {
  // 输入法组词中的回车只是选词，不该执行
  if (e.isComposing) return;
  runAt(active.value);
}

watch(
  () => store.ui.paletteOpen,
  (open) => {
    if (!open) return;
    q.value = "";
    active.value = 0;
    void nextTick(() => inputEl.value?.focus());
  }
);
</script>

<template>
  <ModalDialog
    :open="store.ui.paletteOpen"
    :card="false"
    mask-padding="0 24px 14vh"
    :z-index="115"
    @close="store.ui.paletteOpen = false"
  >
    <div class="palette" role="dialog" aria-label="命令面板">
      <div class="pal-head">
        <Command :size="13" :stroke-width="1.8" class="pal-ico" />
        <input
          ref="inputEl"
          v-model="q"
          data-autofocus
          class="pal-input"
          placeholder="搜主机、标签、面板页签或动作…"
          spellcheck="false"
          @keydown.down.prevent="move(1)"
          @keydown.up.prevent="move(-1)"
          @keydown.enter.prevent="onEnter"
        />
        <kbd class="pal-kbd">Esc</kbd>
      </div>

      <div ref="listEl" class="pal-list scroll-y">
        <template v-for="g in grouped" :key="g.group">
          <p class="pal-group">{{ g.group }}</p>
          <button
            v-for="row in g.items"
            :key="row.item.key"
            :data-idx="row.index"
            class="pal-row"
            :class="{ on: row.index === active }"
            @mousemove="active = row.index"
            @click="runAt(row.index)"
          >
            <component :is="row.item.icon" :size="13" :stroke-width="1.5" class="pal-row-ico" />
            <span class="pal-row-main">
              <span class="pal-row-title ellipsis">{{ row.item.title }}</span>
              <span class="pal-row-sub ellipsis">{{ row.item.sub }}</span>
            </span>
            <kbd v-if="row.item.hint" class="pal-kbd">{{ row.item.hint }}</kbd>
          </button>
        </template>

        <p v-if="!results.length" class="pal-empty">没有匹配「{{ q }}」的主机、标签或动作。</p>
        <p v-else-if="hiddenHosts" class="pal-note">
          另有 {{ hiddenHosts }} 台主机没列出来 —— 接着输入名字或地址就能搜到。
        </p>
      </div>

      <p class="pal-foot">
        <span><kbd class="pal-kbd">↑</kbd><kbd class="pal-kbd">↓</kbd> 选择</span>
        <span><kbd class="pal-kbd">Enter</kbd> 执行</span>
        <span class="pal-foot-note">主机只在能自认证时才顺手连上，否则落在密码框</span>
      </p>
    </div>
  </ModalDialog>
</template>

<style scoped>
.palette {
  display: flex;
  flex-direction: column;
  width: min(560px, 100%);
  max-height: 62vh;
  overflow: hidden;
  background: var(--c-bg-surface);
  border: 1px solid var(--c-border-strong);
  border-radius: var(--r-md);
  box-shadow: 0 18px 48px rgba(16, 24, 40, 0.22);
}

.pal-head {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
  height: 40px;
  border-bottom: 1px solid var(--c-border-subtle);
}
.pal-ico {
  color: var(--c-text-tertiary);
}
.pal-input {
  flex: 1 1 auto;
  min-width: 0;
  height: 100%;
  font: inherit;
  font-size: var(--fs-13);
  color: var(--c-text-primary);
  background: transparent;
}
.pal-input::placeholder {
  color: var(--c-text-tertiary);
}

.pal-list {
  flex: 1 1 auto;
  min-height: 0;
  padding: 4px 0 6px;
  overflow-y: auto;
}

.pal-group {
  margin: 0;
  padding: 8px 12px 4px;
  font-size: 10px;
  letter-spacing: 0.04em;
  color: var(--c-text-tertiary);
}

.pal-row {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 5px 12px;
  text-align: left;
  color: var(--c-text-secondary);
}
.pal-row.on {
  background: var(--c-accent-soft);
  color: var(--c-text-primary);
}
.pal-row-ico {
  flex: 0 0 auto;
  color: var(--c-text-tertiary);
}
.pal-row.on .pal-row-ico {
  color: var(--c-accent);
}
.pal-row-main {
  display: flex;
  flex: 1 1 auto;
  min-width: 0;
  flex-direction: column;
  gap: 1px;
}
.pal-row-title {
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.pal-row-sub {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}

/* 快捷键提示：占位而不是对齐右边缘，长文案不至于被挤到换行 */
.pal-kbd {
  flex: 0 0 auto;
  padding: 1px 5px;
  font-family: inherit;
  font-size: 10px;
  color: var(--c-text-tertiary);
  background: var(--c-bg-subtle);
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-xs);
}

.pal-empty {
  margin: 0;
  padding: 22px 16px;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
  text-align: center;
}

/* 主机没列全时的说明：一行小字，不做成可点行（点了也没动作） */
.pal-note {
  margin: 0;
  padding: 2px 12px 8px;
  font-size: 10px;
  color: var(--c-text-tertiary);
}

.pal-foot {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 10px;
  margin: 0;
  padding: 6px 12px;
  border-top: 1px solid var(--c-border-subtle);
  font-size: 10px;
  color: var(--c-text-tertiary);
}
.pal-foot-note {
  margin-left: auto;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

@media (max-width: 720px) {
  .pal-foot-note {
    display: none;
  }
}
</style>
