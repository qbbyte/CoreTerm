<script setup lang="ts">
/**
 * 主机库：管理会话的那一页（搜索、分组、编辑、删除、导入导出、点一行直连）。
 *
 * 布局参考 Motty 的「分组表格」：没有侧边分组树，分组直接是一条带色标题行，
 * 主机行排在自己的标题下面；标题可折叠、可当拖放落点，悬停时露出新建 / 改名 /
 * 排序 / 删除。早前这一页自带一棵 196px 的分组树，而左列本来就有一棵会话树，
 * 一个标签都没开时屏幕中间并排两棵同构的树 —— 现在这一页不再有树，双树从结构上消失。
 *
 * 行是扁平一维数组（标题行 34px / 新建立 34px / 主机行 44px 混排），
 * 所以虚拟滚动用变高版本（composables/useVariableList）。
 */

import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import {
  Pencil,
  Plus,
  RefreshCw,
  Star,
  Trash2,
  FileDown,
  Search,
  ChevronRight,
  ChevronUp,
  ChevronDown,
  FolderPlus,
  Layers,
  Terminal,
  X,
  Zap,
} from "lucide-vue-next";

import OsIcon from "./common/OsIcon.vue";
import ConfirmDialog from "./common/ConfirmDialog.vue";
import LocalTermDialog from "./LocalTermDialog.vue";
import WorksetsDialog from "./WorksetsDialog.vue";
import { brandTint, hasBrandGlyph } from "./common/osBadge";
import { useVariableList } from "../composables/useVariableList";
import { useHostDrag } from "../composables/useHostDrag";
import { useHostTree, RECENT_FILTER } from "../composables/useHostTree";
import { useHostGroupEditor } from "../composables/useHostGroupEditor";
import {
  deleteSession,
  openSession,
  probeOs,
  quickConnect,
  reorderGroup,
  store,
  toggleStar,
} from "../store";
import { normalizeGroup, splitGroup, type GroupNode } from "../utils/groups";
import { isImeEnter } from "../utils/keyboard";
import type { SessionMeta } from "../types";

const q = ref("");

// 筛选（全部 / 最近连接）、分组树、收起集合
const { filter, tree, recentSessions, recentRank, collapsed, toggleNode } = useHostTree();

// 指针拖拽移动：主机进分组、分组换父级、拖到「全部主机」移出分组
const { drag, hoverPath, ghost, beginPress, isClickAfterDrag } = useHostDrag();

/**
 * 应用内确认弹窗。
 *
 * 原生 `confirm()` 在 WebView 里弹出的是系统对话框，和整套玻璃弹窗两个语言，
 * 也没地方把「哪台机器、哪个分组、几台主机」排清楚；这里先把后果说明白话。
 */
const ask = ref<null | {
  title: string;
  detail: string;
  run: () => unknown;
  confirmText?: string;
}>(null);

function confirmThen(title: string, detail: string, run: () => unknown, confirmText?: string) {
  ask.value = { title, detail, run, confirmText };
}

async function runAsk() {
  const a = ask.value;
  ask.value = null;
  if (a) await a.run();
}

// 分组就地编辑：新建（可指定父级）、改名、解散 / 删除
const {
  renaming,
  renameText,
  renameEl,
  beginRename,
  commitRename,
  creating,
  createParent,
  newGroupText,
  newGroupEl,
  beginCreate,
  cancelCreate,
  commitCreate,
  dissolve,
} = useHostGroupEditor({ collapsed, confirmThen, onCreated });

// ------------------------------------------------------------ 快速连接
const quick = ref("");
const quickErr = ref("");
const quickEl = ref<HTMLInputElement | null>(null);

watch(quick, () => {
  quickErr.value = "";
});

/** 回车即连：已有同一台机器就打开已有会话，否则开一个临时标签 */
async function doQuick() {
  if (!quick.value.trim()) return;
  const r = await quickConnect(quick.value);
  if (!r.ok) {
    quickErr.value = r.error ?? "地址格式不对";
    return;
  }
  quick.value = "";
  quickErr.value = "";
  quickEl.value?.blur();
}

// 中文输入法按回车是在选词，不能拿半截拼音去连接
function onQuickEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  void doQuick();
}

function onCreateEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  commitCreate();
}

function onRenameEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  commitRename();
}

/** 搜索框：Ctrl+Shift+F 从终端或别的页面跳过来时聚焦并全选 */
const searchEl = ref<HTMLInputElement | null>(null);
watch(
  () => store.ui.hostSearchFocus,
  (on) => {
    if (!on) return;
    nextTick(() => {
      searchEl.value?.focus();
      searchEl.value?.select();
      store.ui.hostSearchFocus = false;
    });
  },
  { immediate: true }
);

/** 已打开的标签才有连接状态，其余一律"未连接" */
function stateOf(s: SessionMeta) {
  const tab = store.tabs.find((t) => t.id === s.id);
  if (!tab) return { text: "未连接", cls: "off" };
  if (tab.status === "online") return { text: "已连接", cls: "on" };
  if (tab.status === "connecting") return { text: "连接中", cls: "busy" };
  return { text: "已断开", cls: "off" };
}

// 上一次拖动结束后的那次 click 只用来收尾，不打开会话
function onRowClick(s: SessionMeta) {
  if (isClickAfterDrag()) return;
  openSession(s);
}

// ------------------------------------------------------------ 行模型
interface GroupRow {
  type: "group";
  path: string;
  name: string;
  depth: number;
  /** 含子目录的主机数 */
  total: number;
  kidCount: number;
  closed: boolean;
  ungrouped: boolean;
}
interface HostRow {
  type: "host";
  session: SessionMeta;
  depth: number;
}
/** 新建分组的输入行：贴在父级标题下面 */
interface CreateRow {
  type: "create";
  depth: number;
}
type Row = GroupRow | HostRow | CreateRow;

const H_GROUP = 34;
const H_HOST = 44;

const kw = computed(() => q.value.trim().toLowerCase());

/** 搜索命中：名字、地址、user@host、系统、分组都能搜 */
function hit(s: SessionMeta, needle: string): boolean {
  if (!needle) return true;
  return (
    s.name.toLowerCase().includes(needle) ||
    s.host.toLowerCase().includes(needle) ||
    s.user.toLowerCase().includes(needle) ||
    (s.group ?? "").toLowerCase().includes(needle) ||
    // 系统列也能搜：想找「哪几台是 CentOS」时不用挨个看
    (s.osName ?? "").toLowerCase().includes(needle) ||
    (s.osDistro ?? "").toLowerCase().includes(needle)
  );
}

/** 星标压在最前；Array.sort 稳定，同组内仍保持会话表里的原顺序 */
function starFirst(list: SessionMeta[]): SessionMeta[] {
  return [...list].sort((a, b) => Number(!!b.starred) - Number(!!a.starred));
}

/** 最近连接、以及正在搜索时不做分组：结果散落在折叠的分组里比没有结果更恼人 */
const flatMode = computed(() => filter.value === RECENT_FILTER || !!kw.value);

const rows = computed<Row[]>(() => {
  const needle = kw.value;
  const list = store.sessions.filter((s) => hit(s, needle));

  if (filter.value === RECENT_FILTER) {
    return [...list]
      .filter((s) => recentRank.value.has(s.id))
      .sort((a, b) => (recentRank.value.get(a.id) ?? 0) - (recentRank.value.get(b.id) ?? 0))
      .map((s) => ({ type: "host" as const, session: s, depth: 0 }));
  }

  if (needle) {
    return starFirst(list).map((s) => ({ type: "host" as const, session: s, depth: 0 }));
  }

  const out: Row[] = [];
  if (creating.value && !createParent.value) out.push({ type: "create", depth: 0 });

  const walk = (nodes: GroupNode[]) => {
    for (const n of nodes) {
      const closed = collapsed.value.has(n.path);
      out.push({
        type: "group",
        path: n.path,
        name: n.name,
        depth: n.depth,
        total: n.total,
        kidCount: n.children.length,
        closed,
        ungrouped: n.path === "",
      });
      // 新建输入行贴在父级标题下，哪怕父级是空的
      if (creating.value && createParent.value === n.path) {
        out.push({ type: "create", depth: n.depth + 1 });
      }
      if (closed) continue;
      walk(n.children);
      const own = starFirst(store.sessions.filter((s) => normalizeGroup(s.group ?? "") === n.path));
      for (const s of own) out.push({ type: "host", session: s, depth: n.depth + 1 });
    }
  };
  walk(tree.value);
  return out;
});

function rowHeight(r: Row): number {
  return r.type === "host" ? H_HOST : H_GROUP;
}

function rowKey(r: Row): string {
  if (r.type === "group") return `g:${r.path}`;
  if (r.type === "create") return "create";
  return `h:${r.session.id}`;
}

const {
  el: tableEl,
  slice: visibleRows,
  offsetY,
  bodyH,
  onScroll,
  resetScroll,
  scrollToIndex,
} = useVariableList(rows, rowHeight);

// 换搜索词 / 换筛选项后行数会变，停在原滚动位置会渲染成空表
watch([q, filter], () => resetScroll());

/** 新建完把新标题滚进视口并闪一下，否则容易以为没建成 */
const flash = ref("");
let flashTimer = 0;

function onCreated(path: string) {
  nextTick(() => {
    const i = rows.value.findIndex((r) => r.type === "group" && r.path === path);
    if (i >= 0) scrollToIndex(i, 96);
    flash.value = path;
    window.clearTimeout(flashTimer);
    flashTimer = window.setTimeout(() => (flash.value = ""), 1200);
  });
}

onBeforeUnmount(() => window.clearTimeout(flashTimer));

function toggleGroup(r: GroupRow) {
  if (isClickAfterDrag()) return;
  if (!r.kidCount && !r.total) return; // 空分组没什么可折的
  toggleNode(r.path);
}

// ------------------------------------------------------------ 展示
/** 分组列的胶囊只放叶子名，完整路径进 title，窄列也不至于被截成「生产…」 */
function groupLabel(s: SessionMeta) {
  return splitGroup(s.group ?? "").slice(-1)[0] ?? "";
}

/** 分组名决定图标与标题色条：同一组的主机一眼能归到一起（按根分组算，子树共用一色） */
const PALETTE = ["#2f6bff", "#0b7285", "#1a7f37", "#4c5bd4", "#57606a"];

function pickTint(key: string): string {
  let h = 0;
  for (let i = 0; i < key.length; i += 1) h = (h * 31 + key.charCodeAt(i)) % 997;
  return PALETTE[h % PALETTE.length];
}

function tintOf(s: SessionMeta) {
  return pickTint(splitGroup(s.group ?? "")[0] || s.name);
}

/** 标题行的色条：未分组不是一个真分组，用边框色压暗一档 */
function tintOfPath(path: string): string {
  if (!path) return "var(--c-border-strong)";
  return pickTint(splitGroup(path)[0]);
}

/** 深色两套主题（品牌色需要另一档明度区间） */
const darkTheme = computed(() => store.ui.uiTheme === "dark" || store.ui.uiTheme === "night");

/**
 * 色块配色：默认按系统取品牌色（认得出来的橙 / 红 / 蓝），
 * 设置里关掉、或这台机还没探测出系统时，退回分组色。
 */
function tintFor(s: SessionMeta): string {
  if (store.ui.osIconBrand) {
    const brand = brandTint(s.osDistro ?? "", s.os ?? "", darkTheme.value);
    if (brand) return brand;
  }
  return tintOf(s);
}

/** 品牌色自带明度校正，此时不要再让深色主题的 CSS 抬亮二次加工 */
function isBrandRow(s: SessionMeta): boolean {
  return store.ui.osIconBrand && hasBrandGlyph(s.osDistro ?? "", s.os ?? "");
}

/** 系统列：优先 PRETTY_NAME，去掉括号里的代号（`(Blue Onyx)` 这类对认系统没帮助） */
function osLabel(s: SessionMeta): string {
  const name = (s.osName || "").replace(/\s*\([^)]*\)\s*$/, "").trim();
  if (name) return name;
  if (s.osDistro) return s.osDistro;
  if (s.os) return s.os;
  return "未识别";
}

function createNew() {
  store.ui.editing = null;
  store.ui.newSessionOpen = true;
}

/** 本地终端选择器：列表由后端探测，选中即开标签 */
const localOpen = ref(false);
/** 工作集：把常一起看的几台存成一条，点一下摆出标签 */
const worksetsOpen = ref(false);

function edit(s: SessionMeta) {
  store.ui.editing = { ...s };
  store.ui.newSessionOpen = true;
}

function remove(s: SessionMeta) {
  const addr = `${s.user}@${s.host}${s.port === 22 ? "" : `:${s.port}`}`;
  confirmThen(`删除会话「${s.name}」？`, `${addr} · 不可撤销，已存的密码也会一起清掉。`, () =>
    deleteSession(s.id)
  );
}

/** 这一行是否连着：连着才能跑识别（识别走的是已建立会话上的 `exec`） */
function liveId(s: SessionMeta): string {
  const tab = store.tabs.find((t) => t.id === s.id);
  if (!tab || tab.status !== "online") return "";
  return store.conns[s.id]?.sessionId ?? "";
}

/** 正在识别的行：按钮转起来，避免连点 */
const probing = ref("");

async function probeNow(s: SessionMeta) {
  const sid = liveId(s);
  if (!sid || probing.value) return;
  probing.value = s.id;
  try {
    await probeOs(sid, s);
  } finally {
    probing.value = "";
  }
}
</script>

<template>
  <div class="board">
    <div class="bhead">
      <label class="search-wrap">
        <Search :size="13" :stroke-width="1.5" class="search-icon" />
        <input
          ref="searchEl"
          v-model="q"
          class="search"
          placeholder="搜索主机或 user@hostname"
          spellcheck="false"
          @keydown.esc="q = ''"
        />
      </label>
      <!-- 快速连接：输入 user@host[:port] 回车，已有会话直接打开，否则开临时标签 -->
      <label class="quick-wrap" :class="{ 'quick-bad': !!quickErr }">
        <Zap :size="12" :stroke-width="1.6" class="quick-icon" />
        <input
          ref="quickEl"
          v-model="quick"
          class="quick"
          placeholder="user@host 回车直连"
          spellcheck="false"
          @keydown.enter="onQuickEnter"
          @keydown.esc="quick = ''"
        />
        <span v-if="quickErr" class="quick-err">{{ quickErr }}</span>
      </label>
      <span class="grow"></span>
      <button class="btn-line" @click="localOpen = true">
        <Terminal :size="13" :stroke-width="1.5" />
        本地终端
      </button>
      <button class="btn-line" title="把常一起看的几台存成一条" @click="worksetsOpen = true">
        <Layers :size="13" :stroke-width="1.5" />
        工作集
      </button>
      <button class="btn-line" @click="store.ui.sshImportOpen = true">
        <FileDown :size="13" :stroke-width="1.5" />
        导入
      </button>
      <button class="btn-fill" @click="createNew">
        <Plus :size="13" :stroke-width="1.5" />
        新建主机
      </button>
    </div>

    <!-- 筛选行：「全部主机」同时是拖到根级的落点（拖主机过来 = 移出分组） -->
    <div class="bchips">
      <button
        class="chip"
        :class="{ on: filter === '*', drop: hoverPath === '__root__' }"
        data-drop="root"
        title="全部主机；把主机拖到这里 = 移出分组"
        @click="filter = '*'"
      >
        全部主机
        <span class="chip-n tabular">{{ store.sessions.length }}</span>
      </button>
      <button
        v-if="recentSessions.length"
        class="chip"
        :class="{ on: filter === RECENT_FILTER }"
        @click="filter = filter === RECENT_FILTER ? '*' : RECENT_FILTER"
      >
        最近连接
        <span class="chip-n tabular">{{ recentSessions.length }}</span>
      </button>
      <button class="chip chip-add" title="在根级新建分组（可用 / 分层）" @click="beginCreate()">
        <FolderPlus :size="11" :stroke-width="1.7" />
        新建分组
      </button>
      <span class="bhint">拖到分组标题即可移动</span>
    </div>

    <div class="bmain" :class="{ flat: flatMode }">
      <div class="btable-head">
        <span class="col-main">{{
          flatMode ? (filter === RECENT_FILTER ? "最近连接" : "搜索结果") : "主机"
        }}</span>
        <span class="col-addr">地址</span>
        <span class="col-os">系统</span>
        <span v-if="flatMode" class="col-group">分组</span>
        <span class="col-state">状态</span>
      </div>

      <div ref="tableEl" class="btable scroll-y" @scroll.passive="onScroll">
        <!-- 只渲染可视区：总高撑开滚动条，窗口用 transform 跟手 -->
        <div class="v-body" :style="{ height: `${bodyH}px` }">
          <div class="v-win" :style="{ transform: `translateY(${offsetY}px)` }">
            <template v-for="r in visibleRows" :key="rowKey(r)">
              <!-- 分组标题 -->
              <div
                v-if="r.type === 'group'"
                class="bgroup"
                :class="{
                  closed: r.closed,
                  ungrouped: r.ungrouped,
                  drop: hoverPath === r.path,
                  moving: drag && drag.kind === 'group' && drag.path === r.path,
                  flash: !!flash && flash === r.path,
                }"
                :style="{
                  '--tint': tintOfPath(r.path),
                  paddingLeft: `calc(var(--pad-panel-x) + ${r.depth * 13}px)`,
                }"
                :tabindex="r.ungrouped ? -1 : 0"
                data-drop="group"
                :data-drop-path="r.path"
                :title="r.ungrouped ? '未分组' : `${r.path}（${r.total} 台）`"
                @click="toggleGroup(r)"
                @keydown.enter.self="toggleGroup(r)"
                @mousedown="
                  beginPress(
                    $event,
                    r.path && renaming !== r.path ? { kind: 'group', path: r.path } : null
                  )
                "
              >
                <span class="gbar"></span>
                <span class="gchev">
                  <ChevronRight v-if="r.kidCount || r.total" :size="11" :stroke-width="1.8" />
                </span>
                <input
                  v-if="renaming === r.path"
                  v-model="renameText"
                  class="tinput"
                  spellcheck="false"
                  @click.stop
                  @keydown.enter="onRenameEnter"
                  @keyup.esc="renaming = null"
                  @blur="commitRename"
                  :ref="(el) => (renameEl = el as HTMLInputElement | null)"
                />
                <template v-else>
                  <span class="gname ellipsis">{{ r.name }}</span>
                  <span class="gcount tabular">{{ r.total }}</span>
                  <span class="grow"></span>
                  <span v-if="r.path" class="gacts">
                    <button class="tact" title="新建子分组" @click.stop="beginCreate(r.path)">
                      <FolderPlus :size="11" :stroke-width="1.6" />
                    </button>
                    <button class="tact" title="重命名" @click.stop="beginRename(r.path)">
                      <Pencil :size="10" :stroke-width="1.6" />
                    </button>
                    <button class="tact" title="上移一位" @click.stop="reorderGroup(r.path, -1)">
                      <ChevronUp :size="10" :stroke-width="1.8" />
                    </button>
                    <button class="tact" title="下移一位" @click.stop="reorderGroup(r.path, 1)">
                      <ChevronDown :size="10" :stroke-width="1.8" />
                    </button>
                    <button
                      class="tact"
                      :title="r.total ? '解散分组' : '删除分组'"
                      @click.stop="dissolve(r.path, r.total, r.kidCount > 0)"
                    >
                      <Trash2 :size="10" :stroke-width="1.6" />
                    </button>
                  </span>
                </template>
              </div>

              <!-- 新建分组：就地输入，回车建出来 -->
              <div
                v-else-if="r.type === 'create'"
                class="bcreate"
                :style="{ paddingLeft: `calc(var(--pad-panel-x) + ${r.depth * 13}px)` }"
              >
                <span class="gbar"></span>
                <FolderPlus :size="12" :stroke-width="1.6" class="cicon" />
                <input
                  ref="newGroupEl"
                  v-model="newGroupText"
                  class="tinput"
                  :placeholder="createParent ? '子分组名，回车创建' : '分组名，可用 / 分层'"
                  spellcheck="false"
                  @keydown.enter="onCreateEnter"
                  @keyup.esc="cancelCreate"
                  @blur="commitCreate"
                />
                <button class="tact" title="取消" @click="cancelCreate">
                  <X :size="11" :stroke-width="1.8" />
                </button>
              </div>

              <!-- 主机行 -->
              <div
                v-else
                class="brow"
                :class="{ moving: drag && drag.kind === 'session' && drag.id === r.session.id }"
                :style="{ paddingLeft: `calc(var(--pad-panel-x) + ${r.depth * 13}px)` }"
                tabindex="0"
                @click="onRowClick(r.session)"
                @keydown.enter.self="onRowClick(r.session)"
                @mousedown="
                  beginPress($event, { kind: 'session', id: r.session.id, label: r.session.name })
                "
              >
                <span
                  class="avatar"
                  :class="{ brand: isBrandRow(r.session) }"
                  :style="{
                    '--tint': tintFor(r.session),
                    '--tint-soft': `${tintFor(r.session)}22`,
                  }"
                >
                  <OsIcon
                    :os="r.session.os"
                    :distro="r.session.osDistro"
                    :name="r.session.osName"
                    :size="15"
                  />
                </span>
                <span class="cell-main">
                  <span class="name-line">
                    <Star
                      v-if="r.session.starred"
                      class="name-star"
                      :size="10"
                      :stroke-width="1.6"
                      fill="currentColor"
                    />
                    <b class="name ellipsis">{{ r.session.name }}</b>
                  </span>
                  <span class="sub ellipsis">{{ r.session.user }}@{{ r.session.host }}</span>
                </span>
                <span class="cell-addr tabular"
                  >{{ r.session.host
                  }}<template v-if="r.session.port !== 22">:{{ r.session.port }}</template></span
                >
                <span
                  class="cell-os ellipsis"
                  :class="{ muted: osLabel(r.session) === '未识别' }"
                  :title="r.session.osName || osLabel(r.session)"
                >
                  {{ osLabel(r.session) }}
                </span>
                <!-- 分组铺成标题时这一列是重复信息，只在搜索 / 最近连接里出现 -->
                <span v-if="flatMode" class="cell-group">
                  <span v-if="r.session.group" class="pill" :title="r.session.group">
                    {{ groupLabel(r.session) }}
                  </span>
                </span>
                <span class="cell-state">
                  <span
                    class="dot"
                    :class="
                      stateOf(r.session).cls === 'on'
                        ? 'dot-online'
                        : stateOf(r.session).cls === 'busy'
                          ? 'dot-connecting'
                          : 'dot-offline'
                    "
                  ></span>
                  {{ stateOf(r.session).text }}
                </span>
                <span class="acts">
                  <button
                    class="mini"
                    :class="{ 'star-on': r.session.starred }"
                    :title="r.session.starred ? '取消星标' : '星标置顶'"
                    @click.stop="toggleStar(r.session.id)"
                  >
                    <Star
                      :size="11"
                      :stroke-width="1.5"
                      :fill="r.session.starred ? 'currentColor' : 'none'"
                    />
                  </button>
                  <button
                    v-if="liveId(r.session)"
                    class="mini"
                    :class="{ busy: probing === r.session.id }"
                    title="重新识别系统"
                    @click.stop="probeNow(r.session)"
                  >
                    <RefreshCw :size="11" :stroke-width="1.5" />
                  </button>
                  <button class="mini" title="编辑" @click.stop="edit(r.session)">
                    <Pencil :size="11" :stroke-width="1.5" />
                  </button>
                  <button class="mini" title="删除" @click.stop="remove(r.session)">
                    <Trash2 :size="11" :stroke-width="1.5" />
                  </button>
                </span>
              </div>
            </template>
          </div>
        </div>

        <p v-if="!rows.length" class="bempty">
          <template v-if="!store.sessionsLoaded">正在读取会话…</template>
          <template v-else-if="q">没有匹配的主机</template>
          <template v-else-if="filter === RECENT_FILTER">还没有连过主机</template>
          <template v-else>还没有主机，点右上角「新建主机」，或从 ~/.ssh/config 导入。</template>
        </p>
      </div>
    </div>

    <ConfirmDialog
      :open="!!ask"
      :title="ask?.title ?? ''"
      :detail="ask?.detail ?? ''"
      :confirm-text="ask?.confirmText ?? '删除'"
      @confirm="runAsk"
      @cancel="ask = null"
    />

    <!-- 本地终端：不写会话表，选一个 shell 就开标签 -->
    <LocalTermDialog :open="localOpen" @close="localOpen = false" />

    <!-- 工作集：常一起看的几台，一次摆出标签 -->
    <WorksetsDialog :open="worksetsOpen" @close="worksetsOpen = false" />

    <!-- 指针拖拽的跟手标签；pointer-events 关掉才能反查到下面的投放目标 -->
    <div
      v-if="ghost"
      class="drag-ghost ellipsis"
      :style="{ left: `${ghost.x + 12}px`, top: `${ghost.y + 8}px` }"
    >
      {{ ghost.label }}
    </div>
  </div>
</template>

<style scoped src="./hostsBoard.css"></style>
