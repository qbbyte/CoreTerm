<script setup lang="ts">
/**
 * 主机库：没有打开任何标签时，工作区显示这张表。
 *
 * 不是"空状态提示"，而是可操作的主机清单 —— 搜索、按分组过滤、点一行直接连。
 * 列表数据就是 store.sessions，与左侧会话树同源，不存在两套。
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
  ListTree,
  Terminal,
  X,
  Zap,
} from "lucide-vue-next";

import OsIcon from "./common/OsIcon.vue";
import ConfirmDialog from "./common/ConfirmDialog.vue";
import LocalTermDialog from "./LocalTermDialog.vue";
import { brandTint, hasBrandGlyph } from "./common/osBadge";
import { useVirtualList } from "../composables/useVirtualList";
import {
  createGroup,
  deleteSession,
  dissolveGroup,
  moveGroup,
  openSession,
  probeOs,
  quickConnect,
  regroupSessions,
  renameGroup,
  reorderGroup,
  store,
  toggleStar,
} from "../store";
import {
  assignPlan,
  groupTree,
  isInside,
  leafName,
  splitGroup,
  underGroup,
  type GroupNode,
} from "../utils/groups";
import { isImeEnter } from "../utils/keyboard";
import type { SessionMeta } from "../types";

const q = ref("");
/** `*` 全部；`""` 未分组；其余是分组完整路径（含子树）；`__recent__` 是最近连接的伪分组 */
const filter = ref("*");
const RECENT_FILTER = "__recent__";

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

// ------------------------------------------------------------ 分组树
/** 树 = 会话推导出来的层级 + 用户手动建的空目录；顺序还会叠一份手动排序 */
const tree = computed(() => groupTree(store.sessions, store.emptyGroups, store.groupOrder));

/** 最近连接：只保留仍存在的会话，删掉的自动从列表里消失 */
const recentSessions = computed(() =>
  store.ui.recent
    .map((id) => store.sessions.find((s) => s.id === id))
    .filter((s): s is SessionMeta => !!s)
);
/** 会话 id → 最近一次连接的名次，越小越近 */
const recentRank = computed(() => {
  const m = new Map<string, number>();
  store.ui.recent.forEach((id, i) => m.set(id, i));
  return m;
});

/** 收起的目录路径；空集合就是全展开 */
const collapsed = ref<Set<string>>(new Set());

/** 分组树占 196px，窄工作区默认收起来，把宽度还给地址列 */
const treeOpen = ref(typeof window === "undefined" ? true : window.innerWidth >= 900);

/** 拍平成行来渲染：有展开/收起，就不必写递归组件 */
const treeRows = computed(() => {
  const out: (GroupNode & { kids: boolean })[] = [];
  const walk = (nodes: GroupNode[]) => {
    for (const n of nodes) {
      out.push({ ...n, kids: n.children.length > 0 });
      if (n.children.length && !collapsed.value.has(n.path)) walk(n.children);
    }
  };
  walk(tree.value);
  return out;
});

function toggleNode(path: string) {
  const next = new Set(collapsed.value);
  if (next.has(path)) next.delete(path);
  else next.add(path);
  collapsed.value = next;
}

function pick(path: string) {
  filter.value = filter.value === path ? "*" : path;
}

// 选中的目录被删空（最后一台主机移走后）就退回「全部」，不留空表
watch(tree, (nodes) => {
  if (filter.value === "*" || filter.value === RECENT_FILTER) return;
  const alive = (list: GroupNode[]): boolean =>
    list.some((n) => n.path === filter.value || alive(n.children));
  if (!alive(nodes)) filter.value = "*";
});

// 最近连接清空（会话全被删了）时，「最近连接」这个筛选项也没了，退回全部
watch(recentSessions, (list) => {
  if (!list.length && filter.value === RECENT_FILTER) filter.value = "*";
});

// ------------------------------------------------------- 移动（指针拖拽）
//
// 不用 HTML5 的 dragstart / drop：Windows 上 Tauri 必须开着原生文件拖放
// （SFTP 从资源管理器拖文件上传靠它），而 WebView2 会连带把页面内的 HTML5
// 拖拽吞掉，主机就拖不进目录。改成自己跟鼠标走：按下记起点，越过阈值才算
// 拖拽，松手时用坐标反查投放目标。
type Drag = { kind: "session"; id: string; label: string } | { kind: "group"; path: string };

const drag = ref<Drag | null>(null);
/** 当前悬停的投放目标；`__root__` 表示「全部主机」那一行（拖目录到根级） */
const hoverPath = ref<string | null>(null);
/** 跟手的标签：没有原生 drag image，自己画一个 */
const ghost = ref<{ x: number; y: number; label: string } | null>(null);
/** 已按下但还没越过阈值 —— 此时仍然是普通点击 */
let press: { x: number; y: number; payload: Drag } | null = null;
/**
 * 上一次拖动的结束时间。
 *
 * 不能只用一个布尔标志：拖动没落在任何目录上时也要吞掉这次点击，而 WebView2 的
 * click 可能比 mouseup 晚一拍，用时间戳判断最稳。250ms 足够覆盖，又不会挡住
 * 用户紧接着的第二次正常点击。
 */
let dragEndedAt = 0;
const CLICK_AFTER_DRAG_MS = 250;

/** 位移小于这个值就当点击，避免手抖把「打开」变成「拖动」 */
const DRAG_THRESHOLD = 4;

/**
 * 这个目录能不能接住当前拖的东西。
 *
 * 目录不能拖进自己肚子里 —— 路径前缀替换会把整棵树搬到一个已经不存在的位置，
 * 看起来像"分组凭空消失"，实际是数据被搬没了。
 */
function canDrop(path: string, kind: "session" | "group" | "root"): boolean {
  const d = drag.value;
  if (!d) return false;
  if (kind === "root") return d.kind === "group";
  if (d.kind === "session") return true;
  return d.path !== path && !isInside(path, d.path);
}

function beginPress(e: MouseEvent, payload: Drag | null) {
  if (e.button !== 0 || !payload) return;
  // 按钮与输入框上的按下归它们自己处理
  if ((e.target as HTMLElement).closest("button, input, a")) return;
  // 阻止随拖动选中文字；不影响后续 click
  e.preventDefault();
  press = { x: e.clientX, y: e.clientY, payload };
  window.addEventListener("mousemove", onPressMove);
  window.addEventListener("mouseup", onPressUp);
}

function onPressMove(e: MouseEvent) {
  if (!press) return;
  if (!drag.value) {
    if (
      Math.abs(e.clientX - press.x) < DRAG_THRESHOLD &&
      Math.abs(e.clientY - press.y) < DRAG_THRESHOLD
    ) {
      return;
    }
    drag.value = press.payload;
    document.body.classList.add("is-dragging");
  }
  ghost.value = {
    x: e.clientX,
    y: e.clientY,
    label: press.payload.kind === "session" ? press.payload.label : press.payload.path,
  };
  // 浮层不接收指针事件，因此这里拿到的一定是下面的行 / 目录节点
  const el = document.elementFromPoint(e.clientX, e.clientY) as HTMLElement | null;
  const node = el?.closest<HTMLElement>("[data-drop]");
  let next: string | null = null;
  if (node) {
    if (node.dataset.drop === "root") {
      if (canDrop("", "root")) next = "__root__";
    } else {
      const path = node.dataset.dropPath ?? "";
      if (canDrop(path, "group")) next = path;
    }
  }
  hoverPath.value = next;
}

function onPressUp() {
  const moved = !!drag.value;
  const target = hoverPath.value;
  const d = drag.value;
  cleanupPress();
  if (!moved || !d) {
    // 没越过阈值：这是一次普通点击，放行
    return;
  }
  // 只要真的拖过，无论有没有落点都挡掉紧随其后的 click：
  // 没找到目录时松手也不该顺手打开会话
  dragEndedAt = performance.now();
  if (target === null) return;
  if (d.kind === "session") {
    if (target !== "__root__") void regroupSessions(assignPlan([d.id], target));
  } else {
    void moveGroup(d.path, target === "__root__" ? "" : target);
  }
}

/** 拖动刚结束时的点击只用来收尾，不触发任何跳转 */
function isClickAfterDrag(): boolean {
  return performance.now() - dragEndedAt < CLICK_AFTER_DRAG_MS;
}

function cleanupPress() {
  press = null;
  drag.value = null;
  hoverPath.value = null;
  ghost.value = null;
  document.body.classList.remove("is-dragging");
  window.removeEventListener("mousemove", onPressMove);
  window.removeEventListener("mouseup", onPressUp);
}

onBeforeUnmount(cleanupPress);

/** 行点击：拖动收尾的那一次点击不打开会话 */
function onRowClick(s: SessionMeta) {
  if (isClickAfterDrag()) return;
  openSession(s);
}

function onNodeClick(path: string) {
  if (isClickAfterDrag()) return;
  pick(path);
}

// ------------------------------------------------------- 改名 / 解散
/** 正在改名的路径；`null` 表示没有在改名。不能用空串当"没在改名" —— 未分组节点的 path 就是空串 */
const renaming = ref<string | null>(null);
const renameText = ref("");
/** 改名输入框；只可能有一个，直接拿 DOM 引用做聚焦与全选 */
const renameEl = ref<HTMLInputElement | null>(null);

function beginRename(path: string) {
  renaming.value = path;
  renameText.value = splitGroup(path).slice(-1)[0];
  nextTick(() => renameEl.value?.select());
}

async function commitRename() {
  const path = renaming.value;
  const name = renameText.value.trim();
  renaming.value = null;
  if (path === null || !name) return;
  await renameGroup(path, name);
}

function dissolve(path: string, total: number) {
  confirmThen(
    total ? `解散目录「${path}」？` : `删除空目录「${path}」？`,
    total
      ? `组内 ${total} 台主机退回「未分组」，主机本身不删除。`
      : "目录里没有主机，只删掉这条目录记录。",
    () => dissolveGroup(path)
  );
}

// ------------------------------------------------------- 新建目录
const creating = ref(false);
const newGroupText = ref("");
const newGroupEl = ref<HTMLInputElement | null>(null);

function beginCreate() {
  creating.value = true;
  newGroupText.value = "";
  nextTick(() => newGroupEl.value?.focus());
}

/** 建完直接选中它：空目录建出来看不见等于没建 */
function commitCreate() {
  const name = newGroupText.value.trim();
  creating.value = false;
  newGroupText.value = "";
  if (!name) return;
  const path = createGroup(name);
  if (!path) return;
  // 多级目录的祖先可能正收着，展开到它这一层
  const open = new Set(collapsed.value);
  let acc = "";
  for (const part of splitGroup(path)) {
    acc = acc ? `${acc}/${part}` : part;
    open.delete(acc);
  }
  collapsed.value = open;
  filter.value = path;
}

const rows = computed(() => {
  const kw = q.value.trim().toLowerCase();
  const list = store.sessions.filter((s) => {
    if (filter.value === RECENT_FILTER) {
      if (!recentRank.value.has(s.id)) return false;
    } else if (filter.value !== "*" && !underGroup(s.group ?? "", filter.value)) {
      return false;
    }
    if (!kw) return true;
    return (
      s.name.toLowerCase().includes(kw) ||
      s.host.toLowerCase().includes(kw) ||
      s.user.toLowerCase().includes(kw) ||
      // 系统列也能搜：想找「哪几台是 CentOS」时不用挨个看
      (s.osName ?? "").toLowerCase().includes(kw) ||
      (s.osDistro ?? "").toLowerCase().includes(kw)
    );
  });
  // 「最近连接」按最近一次连接的顺序排，其余视图星标压在最前；
  // Array.sort 是稳定的，同组内仍保持会话表里的原顺序
  if (filter.value === RECENT_FILTER) {
    return [...list].sort(
      (a, b) => (recentRank.value.get(a.id) ?? 0) - (recentRank.value.get(b.id) ?? 0)
    );
  }
  return [...list].sort((a, b) => Number(!!b.starred) - Number(!!a.starred));
});

/**
 * 主机多到几百台时整表渲染会明显掉帧，和 SFTP 一样只渲染可视区。
 * 行高固定 44px（见 `.brow`），所以可以直接按行号算窗口。
 */
const { el: tableEl, slice: visibleRows, offsetY, bodyH, onScroll } = useVirtualList(rows, 44);

// 换搜索词 / 换分组后行数会变少，停在原滚动位置会渲染成空表
watch([q, filter], () => {
  if (tableEl.value) tableEl.value.scrollTop = 0;
});

/** 顶栏那句「在哪个目录里」，多级路径下必须显式说清楚 */
const filterLabel = computed(() => {
  if (filter.value === "*") return "全部主机";
  if (filter.value === RECENT_FILTER) return "最近连接";
  if (filter.value === "") return "未分组";
  return filter.value;
});

/** 分组列只放叶子名，完整路径进 title，窄列也不至于被截成「生产…」 */
function groupLabel(s: SessionMeta) {
  return leafName(s.group ?? "");
}

/** 分组名决定图标颜色：同一组的主机一眼能归到一起（按根分组算，子树共用一色） */
const PALETTE = ["#2f6bff", "#0b7285", "#1a7f37", "#4c5bd4", "#57606a"];
function tintOf(s: SessionMeta) {
  const key = splitGroup(s.group ?? "")[0] || s.name;
  let h = 0;
  for (let i = 0; i < key.length; i += 1) h = (h * 31 + key.charCodeAt(i)) % 997;
  return PALETTE[h % PALETTE.length];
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

function edit(s: SessionMeta) {
  store.ui.editing = { ...s };
  store.ui.newSessionOpen = true;
}

/**
 * 应用内确认。
 *
 * 原生 `confirm()` 在 WebView 里弹出的是系统对话框，和整套玻璃弹窗两个语言，
 * 也没地方把「哪台机器、哪个目录、几台主机」排清楚；这里先把后果说明白话。
 */
const ask = ref<null | { title: string; detail: string; run: () => unknown }>(null);

function confirmThen(title: string, detail: string, run: () => unknown) {
  ask.value = { title, detail, run };
}

async function runAsk() {
  const a = ask.value;
  ask.value = null;
  if (a) await a.run();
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
      <button
        class="btn-icon"
        :class="{ on: treeOpen }"
        :title="treeOpen ? '收起分组树' : '展开分组树'"
        @click="treeOpen = !treeOpen"
      >
        <ListTree :size="15" :stroke-width="1.6" />
      </button>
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
      <button class="btn-line" @click="store.ui.sshImportOpen = true">
        <FileDown :size="13" :stroke-width="1.5" />
        导入
      </button>
      <button class="btn-fill" @click="createNew">
        <Plus :size="13" :stroke-width="1.5" />
        新建主机
      </button>
    </div>

    <div class="bbody" :class="{ 'tree-open': treeOpen }">
      <aside v-if="treeOpen" class="btree">
        <div class="thead">
          <span class="tlabel">分组</span>
          <button class="tact" title="新建目录（可用 / 分层）" @click="beginCreate">
            <FolderPlus :size="12" :stroke-width="1.6" />
          </button>
        </div>
        <div
          class="tnode all"
          :class="{ on: filter === '*', drop: hoverPath === '__root__' }"
          data-drop="root"
          @click="filter = '*'"
        >
          <span class="tname">全部主机</span>
          <span class="tcount tabular">{{ store.sessions.length }}</span>
        </div>
        <!-- 最近连接：不写进目录树，取的是成功连接时记录的顺序 -->
        <div
          v-if="recentSessions.length"
          class="tnode recent"
          :class="{ on: filter === RECENT_FILTER }"
          @click="filter = filter === RECENT_FILTER ? '*' : RECENT_FILTER"
        >
          <span class="tchev off"></span>
          <span class="tname">最近连接</span>
          <span class="tcount tabular">{{ recentSessions.length }}</span>
        </div>
        <!-- 新建目录：就地输入，回车建出来并选中；名字带 / 可一次建多层 -->
        <div v-if="creating" class="tnode">
          <span class="tchev off"></span>
          <input
            ref="newGroupEl"
            v-model="newGroupText"
            class="tinput"
            placeholder="目录名，可用 / 分层"
            spellcheck="false"
            @click.stop
            @keydown.enter="onCreateEnter"
            @keyup.esc="creating = false"
            @blur="commitCreate"
          />
        </div>
        <div
          v-for="n in treeRows"
          :key="n.path || 'ungrouped'"
          class="tnode"
          :class="{
            on: filter === n.path,
            dim: n.path === '',
            drop: hoverPath === n.path,
            moving: drag && drag.kind === 'group' && drag.path === n.path,
          }"
          :style="{ paddingLeft: `${6 + n.depth * 13}px` }"
          :title="n.path || '未分组'"
          :tabindex="n.path ? 0 : -1"
          data-drop="group"
          :data-drop-path="n.path"
          @click="onNodeClick(n.path)"
          @keydown.enter.self="n.path && onNodeClick(n.path)"
          @mousedown="
            beginPress(
              $event,
              n.path && renaming !== n.path ? { kind: 'group', path: n.path } : null
            )
          "
        >
          <span
            class="tchev"
            :class="{ off: !n.kids, closed: collapsed.has(n.path) }"
            @click.stop="n.kids && toggleNode(n.path)"
          >
            <ChevronRight v-if="n.kids" :size="11" :stroke-width="1.8" />
          </span>
          <input
            v-if="renaming === n.path"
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
            <span class="tname ellipsis">{{ n.name }}</span>
            <span class="tcount tabular">{{ n.total }}</span>
            <span v-if="n.path" class="tacts">
              <button class="tact" title="上移一位" @click.stop="reorderGroup(n.path, -1)">
                <ChevronUp :size="10" :stroke-width="1.8" />
              </button>
              <button class="tact" title="下移一位" @click.stop="reorderGroup(n.path, 1)">
                <ChevronDown :size="10" :stroke-width="1.8" />
              </button>
              <button class="tact" title="重命名" @click.stop="beginRename(n.path)">
                <Pencil :size="10" :stroke-width="1.6" />
              </button>
              <button
                class="tact"
                :title="n.total ? '解散目录' : '删除空目录'"
                @click.stop="dissolve(n.path, n.total)"
              >
                <Trash2 :size="10" :stroke-width="1.6" />
              </button>
            </span>
          </template>
        </div>
      </aside>

      <div class="bmain">
        <div class="bsub">
          <span class="bsub-name">{{ filterLabel }}</span>
          <span class="bsub-n tabular">{{ rows.length }} 台</span>
          <!-- 树收起时也得有条退路，不能把用户锁在一个看不见的过滤条件里 -->
          <button v-if="filter !== '*'" class="bsub-x" @click="filter = '*'">
            <X :size="10" :stroke-width="1.8" />
            全部
          </button>
          <span class="grow"></span>
          <span v-if="treeOpen" class="bsub-hint">把主机拖到左侧目录即可移动</span>
        </div>

        <div class="btable-head">
          <span class="col-main">主机</span>
          <span class="col-addr">地址</span>
          <span class="col-os">系统</span>
          <span class="col-group">分组</span>
          <span class="col-state">状态</span>
        </div>

        <div ref="tableEl" class="btable scroll-y" @scroll.passive="onScroll">
          <!-- 只渲染可视区：总高撑开滚动条，窗口用 transform 跟手 -->
          <div class="v-body" :style="{ height: `${bodyH}px` }">
            <div class="v-win" :style="{ transform: `translateY(${offsetY}px)` }">
              <div
                v-for="s in visibleRows"
                :key="s.id"
                class="brow"
                :class="{ moving: drag && drag.kind === 'session' && drag.id === s.id }"
                tabindex="0"
                @click="onRowClick(s)"
                @keydown.enter.self="onRowClick(s)"
                @mousedown="beginPress($event, { kind: 'session', id: s.id, label: s.name })"
              >
                <span
                  class="avatar"
                  :class="{ brand: isBrandRow(s) }"
                  :style="{ '--tint': tintFor(s), '--tint-soft': `${tintFor(s)}22` }"
                >
                  <OsIcon :os="s.os" :distro="s.osDistro" :name="s.osName" :size="15" />
                </span>
                <span class="cell-main">
                  <span class="name-line">
                    <Star
                      v-if="s.starred"
                      class="name-star"
                      :size="10"
                      :stroke-width="1.6"
                      fill="currentColor"
                    />
                    <b class="name ellipsis">{{ s.name }}</b>
                  </span>
                  <span class="sub ellipsis">{{ s.user }}@{{ s.host }}</span>
                </span>
                <span class="cell-addr tabular"
                  >{{ s.host }}<template v-if="s.port !== 22">:{{ s.port }}</template></span
                >
                <span
                  class="cell-os ellipsis"
                  :class="{ muted: osLabel(s) === '未识别' }"
                  :title="s.osName || osLabel(s)"
                >
                  {{ osLabel(s) }}
                </span>
                <span class="cell-group">
                  <span v-if="s.group" class="pill" :title="s.group">{{ groupLabel(s) }}</span>
                </span>
                <span class="cell-state">
                  <span
                    class="dot"
                    :class="
                      stateOf(s).cls === 'on'
                        ? 'dot-online'
                        : stateOf(s).cls === 'busy'
                          ? 'dot-connecting'
                          : 'dot-offline'
                    "
                  ></span>
                  {{ stateOf(s).text }}
                </span>
                <span class="acts">
                  <button
                    class="mini"
                    :class="{ 'star-on': s.starred }"
                    :title="s.starred ? '取消星标' : '星标置顶'"
                    @click.stop="toggleStar(s.id)"
                  >
                    <Star
                      :size="11"
                      :stroke-width="1.5"
                      :fill="s.starred ? 'currentColor' : 'none'"
                    />
                  </button>
                  <button
                    v-if="liveId(s)"
                    class="mini"
                    :class="{ busy: probing === s.id }"
                    title="重新识别系统"
                    @click.stop="probeNow(s)"
                  >
                    <RefreshCw :size="11" :stroke-width="1.5" />
                  </button>
                  <button class="mini" title="编辑" @click.stop="edit(s)">
                    <Pencil :size="11" :stroke-width="1.5" />
                  </button>
                  <button class="mini" title="删除" @click.stop="remove(s)">
                    <Trash2 :size="11" :stroke-width="1.5" />
                  </button>
                </span>
              </div>
            </div>
          </div>

          <p v-if="!rows.length" class="bempty">
            <template v-if="!store.sessionsLoaded">正在读取会话…</template>
            <template v-else-if="q">没有匹配的主机</template>
            <template v-else-if="filter !== '*'">这个分组下还没有主机</template>
            <template v-else>还没有主机，点右上角「新建主机」，或从 ~/.ssh/config 导入。</template>
          </p>
        </div>
      </div>
    </div>

    <ConfirmDialog
      :open="!!ask"
      :title="ask?.title ?? ''"
      :detail="ask?.detail ?? ''"
      @confirm="runAsk"
      @cancel="ask = null"
    />

    <!-- 本地终端：不写会话表，选一个 shell 就开标签 -->
    <LocalTermDialog :open="localOpen" @close="localOpen = false" />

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

<style scoped>
.board {
  display: flex;
  flex-direction: column;
  min-height: 0;
  height: 100%;
  background: var(--c-bg-surface);
}

.bhead {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  flex: 0 0 auto;
  height: 44px;
  padding: 0 var(--pad-panel-x);
  border-bottom: 1px solid var(--c-border-subtle);
}

.search-wrap {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 0 1 320px;
  height: 28px;
  padding: 0 8px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
}
.search-wrap:focus-within {
  border-color: var(--c-accent);
  background: var(--c-bg-surface);
}
.search-icon {
  color: var(--c-text-tertiary);
  flex: 0 0 auto;
}
.search {
  flex: 1 1 auto;
  min-width: 0;
  border: 0;
  outline: none;
  background: transparent;
  font-size: var(--fs-12);
}
.search::placeholder {
  color: var(--c-text-tertiary);
}

/* 快速连接：和搜索框同一套外形，但只收 user@host，回车即走 */
.quick-wrap {
  position: relative;
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 0 1 210px;
  min-width: 150px;
  height: 28px;
  padding: 0 8px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
}
.quick-wrap:focus-within {
  border-color: var(--c-accent);
  background: var(--c-bg-surface);
}
.quick-wrap.quick-bad {
  border-color: var(--c-danger);
}
.quick-icon {
  flex: 0 0 auto;
  color: var(--c-text-tertiary);
}
.quick-wrap:focus-within .quick-icon {
  color: var(--c-accent);
}
.quick {
  flex: 1 1 auto;
  min-width: 0;
  border: 0;
  outline: none;
  background: transparent;
  font-size: var(--fs-12);
}
.quick::placeholder {
  color: var(--c-text-tertiary);
}
/* 报错浮在工具栏下方：不挤布局，也不会把搜索框顶歪 */
.quick-err {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  z-index: 20;
  padding: 4px 8px;
  border: 1px solid var(--c-danger);
  border-radius: var(--r-sm);
  background: var(--c-bg-surface);
  color: var(--c-danger);
  font-size: 11px;
  white-space: nowrap;
}

.btn-line,
.btn-fill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex: 0 0 auto;
  height: 28px;
  padding: 0 10px;
  border-radius: var(--r-sm);
  font-size: var(--fs-12);
}
.btn-line {
  border: 1px solid var(--c-border-strong);
  color: var(--c-text-secondary);
}
.btn-line:hover {
  border-color: var(--c-accent);
  color: var(--c-accent);
}
.btn-fill {
  background: var(--c-accent);
  color: var(--c-on-accent);
}
.btn-fill:hover {
  background: var(--c-accent-hover);
}

/* 分组树开关：常态是灰的，收起时给一点点底表示"这里是关着的" */
.btn-icon {
  display: grid;
  place-items: center;
  flex: 0 0 auto;
  width: 26px;
  height: 26px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: var(--r-sm);
  background: transparent;
  color: var(--c-text-secondary);
}
.btn-icon:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.btn-icon.on {
  color: var(--c-accent);
}

/* 左树右表：分组是有层级的，一排放不下，也不再靠横滚 chips */
.bbody {
  display: flex;
  flex: 1 1 auto;
  min-height: 0;
}
.btree {
  display: flex;
  flex-direction: column;
  gap: 1px;
  flex: 0 0 196px;
  width: 196px;
  padding: 8px 6px 14px;
  border-right: 1px solid var(--c-border-subtle);
  background: var(--c-bg-subtle);
  overflow-y: auto;
  scrollbar-width: thin;
}
.tnode {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: 0 0 auto;
  height: 26px;
  padding: 0 6px;
  border: 0;
  border-radius: var(--r-xs);
  background: transparent;
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  text-align: left;
  cursor: default;
}
.tnode:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.tnode.on {
  background: var(--c-accent-soft);
  color: var(--c-accent);
}
.tnode.all {
  margin-bottom: 3px;
  font-weight: 500;
}
/* 最近连接是伪分组：和真目录隔开一档，点它只筛列表 */
.tnode.recent {
  margin-bottom: 5px;
}
/* 树顶那一行：标题 + 新建目录，压在「全部主机」上方 */
.thead {
  display: flex;
  align-items: center;
  flex: 0 0 auto;
  height: 22px;
  padding: 0 6px;
}
.tlabel {
  flex: 1 1 auto;
  font-size: 10px;
  letter-spacing: 0.04em;
  color: var(--c-text-disabled);
}
/* 未分组不是真分组，压暗一档 */
.tnode.dim .tname {
  color: var(--c-text-disabled);
}
.tnode.on.dim .tname {
  color: var(--c-accent);
}
.tchev {
  display: grid;
  place-items: center;
  flex: 0 0 12px;
  width: 12px;
  height: 12px;
  color: var(--c-text-disabled);
}
.tchev svg {
  transform: rotate(90deg);
  transition: transform 0.12s ease;
}
.tchev.closed svg {
  transform: rotate(0deg);
}
.tchev.off {
  visibility: hidden;
}
.tname {
  flex: 1 1 auto;
  min-width: 0;
}
.tcount {
  flex: 0 0 auto;
  font-size: 10px;
  color: var(--c-text-disabled);
}
.tnode.on .tcount {
  color: var(--c-accent);
  opacity: 0.75;
}
/* 拖拽：可投放的目录描一圈虚边，正在拖的那一项半透明 */
.tnode.drop {
  background: var(--c-accent-soft);
  box-shadow: inset 0 0 0 1px var(--c-accent);
  color: var(--c-accent);
}
.tnode.drop .tname {
  color: var(--c-accent);
}
.tnode.moving,
.brow.moving {
  opacity: 0.4;
}
/* 重命名：就地换成输入框，不改行高，避免整棵树跳一下 */
.tinput {
  flex: 1 1 auto;
  min-width: 0;
  height: 20px;
  padding: 0 4px;
  border: 1px solid var(--c-accent);
  border-radius: var(--r-xs);
  background: var(--c-bg-surface);
  font: inherit;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
  outline: none;
}
.tacts {
  display: none;
  align-items: center;
  gap: 1px;
  flex: 0 0 auto;
}
.tnode:hover .tacts,
.tnode:focus-within .tacts,
.tnode:focus-visible .tacts {
  display: flex;
}
.tnode:hover .tcount,
.tnode:focus-within .tcount {
  display: none;
}
.tact {
  display: grid;
  place-items: center;
  width: 18px;
  height: 18px;
  padding: 0;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--c-text-tertiary);
}
.tact:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

.bmain {
  display: flex;
  flex-direction: column;
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
}
.bsub {
  display: flex;
  align-items: baseline;
  gap: 6px;
  flex: 0 0 auto;
  padding: 8px var(--pad-panel-x) 0;
}
.bsub-name {
  font-size: var(--fs-11);
  font-weight: 500;
  color: var(--c-text-secondary);
}
.bsub-n {
  font-size: 10px;
  color: var(--c-text-disabled);
}
.bsub-x {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 18px;
  margin-left: 2px;
  padding: 0 6px;
  border: 1px solid var(--c-border-subtle);
  border-radius: 999px;
  background: var(--c-bg-subtle);
  font-size: 10px;
  color: var(--c-text-tertiary);
}
.bsub-x:hover {
  border-color: var(--c-border-strong);
  color: var(--c-text-primary);
}
.bsub-hint {
  font-size: 10px;
  color: var(--c-text-disabled);
}

/* 表头与数据行共用同一套列宽，保证 IP 一列对得齐 */
.btable-head,
.brow {
  display: grid;
  grid-template-columns: 28px minmax(0, 1fr) minmax(120px, 200px) minmax(
      96px,
      150px
    ) 96px 82px 78px;
  align-items: center;
  gap: var(--s-2);
}

.btable-head {
  flex: 0 0 auto;
  height: 24px;
  padding: 0 var(--pad-panel-x);
  margin-top: 6px;
  font-size: 10px;
  color: var(--c-text-disabled);
  letter-spacing: 0.04em;
  border-bottom: 1px solid var(--c-border-subtle);
}
.col-main {
  grid-column: 1 / 3;
}

.btable {
  flex: 1 1 auto;
  min-height: 0;
}
/* 虚拟滚动：外层撑出总高，渲染窗口绝对定位后用 transform 跟手 */
.v-body {
  position: relative;
}
.v-win {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  will-change: transform;
}

.brow {
  height: 44px;
  padding: 0 var(--pad-panel-x);
  border-bottom: 1px solid var(--c-border-subtle);
  cursor: default;
}
.brow:hover {
  background: var(--c-bg-hover);
}

.avatar {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: var(--r-sm);
  background: var(--tint-soft);
  color: var(--tint);
}

/* 深色主题下按分组取的色（`#57606a` 这类）压在深底上会糊掉，
   往文字色里掺一点抬亮，色相不变 */
[data-theme="dark"] .avatar,
[data-theme="night"] .avatar {
  color: color-mix(in srgb, var(--tint) 72%, var(--c-text-primary));
}

/* 品牌色在 JS 里已经按主题夹过明度，这里不要再抬一次，否则橙会变成粉 */
.avatar.brand,
[data-theme="dark"] .avatar.brand,
[data-theme="night"] .avatar.brand {
  color: var(--tint);
}

.cell-main {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}
.name {
  font-size: var(--fs-13);
  font-weight: 500;
  color: var(--c-text-primary);
}
/* 名字行：星标固定在文字前，名字本体的省略号仍要生效 */
.name-line {
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
}
.name-line .name {
  flex: 0 1 auto;
  min-width: 0;
}
.name-star {
  flex: 0 0 auto;
  color: var(--c-warning);
}
.sub {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  white-space: nowrap;
}

.cell-addr {
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cell-os {
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
  white-space: nowrap;
}
.cell-os.muted {
  color: var(--c-text-disabled);
}

.pill {
  display: inline-block;
  max-width: 100%;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--c-bg-subtle);
  border: 1px solid var(--c-border-subtle);
  font-size: 10px;
  color: var(--c-text-tertiary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.cell-state {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  white-space: nowrap;
}

/* 操作按钮只在悬停行出现，平时让"状态"独占那一格 */
.acts {
  display: none;
  gap: 2px;
  justify-content: flex-end;
}
.brow:hover .acts {
  display: flex;
}
.brow:hover .cell-state {
  display: none;
}
.mini {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.mini:hover {
  background: var(--c-bg-sunken);
  color: var(--c-text-primary);
}
/* 已星标：常态就是暖色，悬停时不被通用规则改回主文字色 */
.mini.star-on,
.mini.star-on:hover {
  color: var(--c-warning);
}

/* 识别中：图标原地转，宽度不变，行不会抖 */
.mini.busy {
  color: var(--c-accent);
}
.mini.busy :deep(svg) {
  animation: spin 0.9s linear infinite;
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

.bempty {
  margin: 0;
  padding: 40px var(--s-3);
  text-align: center;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}

/* 窄一些的工作区按「分组树开着就先收分组列」的顺序让位：树里已经有层级了，
   分组列纯属重复；树收起来时这一列必须留着，否则分组信息彻底看不见。 */
@media (max-width: 1060px) {
  .btree {
    flex-basis: 168px;
    width: 168px;
  }
}

@media (max-width: 980px) {
  .bbody.tree-open .btable-head,
  .bbody.tree-open .brow {
    grid-template-columns: 28px minmax(0, 1fr) minmax(110px, 1fr) minmax(90px, 140px) 82px 78px;
  }
  .bbody.tree-open .cell-group,
  .bbody.tree-open .col-group {
    display: none;
  }
}

@media (max-width: 880px) {
  .btree {
    flex-basis: 148px;
    width: 148px;
  }
  .bbody .btable-head,
  .bbody .brow {
    grid-template-columns: 28px minmax(0, 1fr) minmax(110px, 1fr) minmax(90px, 120px) 82px 78px;
  }
  .bbody .cell-os,
  .bbody .col-os {
    display: none;
  }
  /* 再窄一档：树开着时连分组列一起收，表只剩主机/地址/状态 */
  .bbody.tree-open .btable-head,
  .bbody.tree-open .brow {
    grid-template-columns: 28px minmax(0, 1fr) minmax(110px, 1fr) 82px 78px;
  }
}

/* 指针拖拽的跟手标签：不能接指针事件，否则 elementFromPoint 查不到投放目标 */
.drag-ghost {
  position: fixed;
  z-index: 60;
  max-width: 220px;
  padding: 3px 8px;
  border: 1px solid var(--c-border-strong);
  border-radius: 6px;
  background: var(--c-bg-elevated);
  font-size: 11px;
  color: var(--c-text-primary);
  pointer-events: none;
}

/* 拖动期间禁止选中文字与文本光标，避免整页泛蓝 */
:global(body.is-dragging) {
  user-select: none;
  cursor: grabbing;
}
</style>
