<script setup lang="ts">
/**
 * 左列上半区：会话树（窄版）。
 *
 * 与主机库那张宽表是同一份数据（store.sessions + 空目录 + 手动排序），但用途不同：
 * 这里只管「切机器」和「拖进拖出分组」，一行一台机器，宽度只有 212–300px；
 * 编辑地址、私钥、代理、转发这些事仍在主机库里做（树里给个铅笔按钮跳过去）。
 *
 * 折叠状态存在 localStorage（composables/useCollapsedGroups，键 coreterm.collapsedGroups）：
 * 收起一个大组再切视图、重开窗口时还是收着的；目录被删掉后那条记录会被剪掉。
 *
 * 行是虚拟滚动的：只挂视口附近的行（固定 24px 行高才能直接算下标），
 * 几千台机器也不会往 DOM 里塞几千个带图标的节点。
 *
 * 键盘：Tab 进树 → ↑↓ 走行，→ 展开 / 进子级，← 收起 / 回父级，Enter 连接或展开，
 * F2 编辑当前主机。用 roving tabindex：焦点始终落在某一行上，Tab 不会在几百行里
 * 逐个跳，只在「进树」与「出树」各一次。
 *
 * 右键：主机给 连接 / 编辑 / 复制地址 / 星标 / 删除；目录给 新建子分组 / 解散。
 * 删除、解散这类不可撤销的动作先弹应用内确认 —— 树里没有别的撤销入口。
 */

import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  ChevronRight,
  Copy,
  Folder,
  FolderOpen,
  FolderPlus,
  Pencil,
  Plus,
  Search,
  Server,
  Star,
  Terminal,
  Trash2,
  X,
} from "lucide-vue-next";

import OsIcon from "./common/OsIcon.vue";
import {
  createGroup,
  deleteSession,
  dissolveGroup,
  openSession,
  store,
  toggleStar,
} from "../store";
import { useHostDrag } from "../composables/useHostDrag";
import { useCollapsedGroups } from "../composables/useCollapsedGroups";
import { allGroupPaths, groupTree } from "../utils/groups";
import { hostRows, recentRows, type HostRow } from "../utils/hostTree";
import type { SessionMeta } from "../types";

const emit = defineEmits<{
  /** 点了某台机器（已经切到终端视图） */
  connect: [id: string];
}>();

/** 「最近连接」是伪分组，与真实目录共用折叠集合，用这个键区分 */
const RECENT_KEY = "__recent__";

const q = ref("");
const { collapsed, toggle: togglePath, prune } = useCollapsedGroups("tree");

const tree = computed(() => groupTree(store.sessions, store.emptyGroups, store.groupOrder));
const rows = computed(() => hostRows(store.sessions, tree.value, collapsed.value, q.value));
const recent = computed(() => recentRows(store.sessions, store.ui.recent, 5));
const searching = computed(() => q.value.trim().length > 0);
const recentOpen = computed(() => !collapsed.value.has(RECENT_KEY));

/* 落盘的路径可能对应早就删掉的目录：等会话真加载完，再按当前树剪一次 */
watch(
  [() => store.sessionsLoaded, tree],
  () => {
    if (!store.sessionsLoaded) return;
    prune([RECENT_KEY, ...allGroupPaths(store.sessions, store.emptyGroups)]);
  },
  { immediate: true }
);

const { hoverPath, ghost, beginPress, isClickAfterDrag } = useHostDrag();

/** 缩进按层级算，超过 4 层就不再往右推：窄列里再推名字就没了 */
function indent(depth: number): string {
  return `${6 + Math.min(depth, 4) * 12}px`;
}

function toggle(path: string) {
  togglePath(path);
}

function connect(s: SessionMeta) {
  // 拖动刚结束的那次 click 只是收尾，不该顺手连上去
  if (isClickAfterDrag()) return;
  openSession(s);
  emit("connect", s.id);
}

/** 同理：拖着目录去改父级，松手那一下不该把目录又折叠起来 */
function pickGroup(path: string) {
  if (isClickAfterDrag()) return;
  toggle(path);
}

function edit(s: SessionMeta) {
  closeMenu();
  store.ui.editing = s;
  store.ui.newSessionOpen = true;
}

function create() {
  closeMenu();
  store.ui.editing = null;
  store.ui.newSessionOpen = true;
}

/** 已打开标签的运行状态：给树上一盏小灯，和终端页签保持一致 */
function tabState(id: string): "online" | "offline" | "" {
  const t = store.tabs.find((x) => x.id === id);
  return t ? (t.status === "online" ? "online" : "offline") : "";
}

function rowClass(r: HostRow) {
  return {
    group: r.type === "group",
    ungrouped: r.ungrouped,
    // 折叠状态决定小三角朝向：漏了这一条，收起的目录也画成「展开」的样子
    closed: r.type === "group" && !!r.closed,
    on: r.type === "host" && store.activeTab === r.key,
    "drop-hot": r.type === "group" && hoverPath.value === r.key,
  };
}

// ---------------------------------------------------------------- 键盘导航

/** 可导航的一行：DOM 上的键与 data-k 一一对应 */
interface NavItem {
  /** `g:<路径>` 表示分组，`h:<id>` 主树里的主机，`r:<id>` 最近连接里的主机 */
  key: string;
  type: "group" | "host";
  depth: number;
  closed?: boolean;
  path?: string;
  session?: SessionMeta;
}

/**
 * 拍平成一条导航序列。最近连接里的同一台机器会以 `r:` 键再出现一次，
 * 用不同的键是为了让「↑↓ 走到哪一行」和「焦点落在哪一行」永远对得上
 * （否则 focusRow 会命中主树里那一行，焦点直接从顶上跳走）。
 */
const navItems = computed<NavItem[]>(() => {
  const list: NavItem[] = [];
  if (!searching.value && recent.value.length) {
    list.push({
      key: `g:${RECENT_KEY}`,
      type: "group",
      depth: 0,
      closed: !recentOpen.value,
      path: RECENT_KEY,
    });
    if (recentOpen.value) {
      for (const s of recent.value)
        list.push({ key: `r:${s.id}`, type: "host", depth: 1, session: s });
    }
  }
  for (const r of rows.value) {
    list.push({
      key: r.type === "group" ? `g:${r.key}` : `h:${r.key}`,
      type: r.type,
      depth: r.depth,
      closed: r.type === "group" ? !!r.closed : undefined,
      path: r.type === "group" ? r.key : undefined,
      session: r.session,
    });
  }
  return list;
});

const bodyEl = ref<HTMLElement | null>(null);
const activeKey = ref("");

// ---------------------------------------------------------------- 虚拟滚动

/**
 * 树里可能有几千台机器（600 台就已经是 14400px 的面板），每行还带图标、铅笔按钮、
 * 右键菜单和拖拽落点 —— 全量渲染时 hover 命中与 v-for diff 都会跟着行数涨。
 * 所以只渲染视口上下各 OVERSCAN 行。
 *
 * 行高固定 24px 才敢直接拿偏移算下标；一旦某个行变成可变高，这条捷径就废了
 * （主机库那张表行高 34 / 44 两种，用的是 utils/virtual.ts 的变高版本）。
 */
const ROW_H = 24;
/** .ht-body 的 padding-top：滚动内容从这里往下开始 */
const PAD_TOP = 4;
const OVERSCAN = 8;

type DispRow =
  | { tag: "recentGroup"; k: string }
  | { tag: "recentHost"; k: string; session: SessionMeta }
  | { tag: "row"; k: string; row: HostRow };

/**
 * 「最近连接」与主树拍平成同一条序列：窗口、键盘下标、行偏移共用一套坐标，
 * 不用为伪分组再算一次偏移。
 */
const dispRows = computed<DispRow[]>(() => {
  const list: DispRow[] = [];
  if (!searching.value && recent.value.length) {
    list.push({ tag: "recentGroup", k: `g:${RECENT_KEY}` });
    if (recentOpen.value) {
      for (const s of recent.value) list.push({ tag: "recentHost", k: `r:${s.id}`, session: s });
    }
  }
  for (const r of rows.value) {
    list.push({ tag: "row", k: r.type === "group" ? `g:${r.key}` : `h:${r.key}`, row: r });
  }
  return list;
});

/** 新建目录的输入行在序列之上，也要占一行高 */
const headH = computed(() => (creating.value ? ROW_H : 0));

const scrollTop = ref(0);
const viewH = ref(0);

const totalH = computed(() => headH.value + dispRows.value.length * ROW_H);

/** 窗口起点：允许为空，留给首帧（还没量到高度时整棵渲染） */
const winStart = computed(() => {
  const n = dispRows.value.length;
  if (!viewH.value) return 0;
  const first = scrollTop.value - PAD_TOP - headH.value;
  return Math.max(0, Math.min(n, Math.floor(first / ROW_H) - OVERSCAN));
});

const winEnd = computed(() => {
  const n = dispRows.value.length;
  // 量不到高度（首帧、面板被 display:none 收起来）时只挂开头 60 行：
  // 铺得满一屏，又不会因为「高度未知」把几千行全塞进 DOM；量到后立刻按真实视口重算
  if (!viewH.value) return Math.min(n, 60);
  const first = scrollTop.value - PAD_TOP - headH.value;
  return Math.max(0, Math.min(n, Math.ceil((first + viewH.value) / ROW_H) + OVERSCAN));
});

const winRows = computed(() => dispRows.value.slice(winStart.value, winEnd.value));
const winTop = computed(() => headH.value + winStart.value * ROW_H);

/** 第 i 行的顶边（相对滚动内容原点，含 padding-top） */
function rowTop(i: number): number {
  return PAD_TOP + headH.value + i * ROW_H;
}

let ro: ResizeObserver | null = null;

function measure() {
  viewH.value = bodyEl.value?.clientHeight ?? 0;
}

function onBodyScroll() {
  scrollTop.value = bodyEl.value?.scrollTop ?? 0;
}

/**
 * 键盘走到视口外的行时先把滚动条挪过去。
 * 直接写 scrollTop 而不是 scrollIntoView：目标行还没渲染，没有元素可滚；
 * 写完立刻读回真实值（浏览器会夹到合法范围）并同步进 ref，免得等 scroll 事件
 * 才重算窗口、下一帧仍然找不到 DOM。
 */
function revealRow(i: number) {
  const body = bodyEl.value;
  if (!body || i < 0) return;
  const top = rowTop(i);
  const bottom = top + ROW_H;
  if (top - PAD_TOP < body.scrollTop) {
    body.scrollTop = Math.max(0, top - PAD_TOP);
  } else if (bottom > body.scrollTop + body.clientHeight) {
    body.scrollTop = bottom - body.clientHeight;
  } else {
    return;
  }
  scrollTop.value = body.scrollTop;
}

/** 不写属性选择器：目录名里带引号或斜杠时 `[data-k="…"]` 会失效，逐个比 dataset 更稳 */
function rowEl(key: string): HTMLElement | null {
  const body = bodyEl.value;
  if (!body) return null;
  for (const el of body.querySelectorAll<HTMLElement>("[data-k]")) {
    if (el.dataset.k === key) return el;
  }
  return null;
}

async function focusRow(key: string) {
  activeKey.value = key;
  const at = navItems.value.findIndex((it) => it.key === key);
  if (at >= 0) revealRow(at);
  await nextTick();
  let el = rowEl(key);
  // 窗口重算晚一帧时再等一次，别让焦点落在容器上、下一次按键从头开始
  if (!el) {
    await nextTick();
    el = rowEl(key);
  }
  if (!el) return;
  el.focus({ preventScroll: true });
}

/** Tab 进树时把焦点从容器挪到「上次那一行」（没有就从第一行开始） */
function onBodyFocus() {
  if (document.activeElement !== bodyEl.value) return;
  const key = activeKey.value || navItems.value[0]?.key;
  if (key) void focusRow(key);
}

/** 搜索框里按下 ↓ 直接进树：不用先 Tab 一圈 */
function jumpIntoTree() {
  const first = navItems.value[0];
  if (first) void focusRow(first.key);
}

function activate(item: NavItem) {
  if (item.type === "group" && item.path) {
    toggle(item.path);
    return;
  }
  if (item.session) connect(item.session);
}

function onBodyKeydown(e: KeyboardEvent) {
  // 树里的输入框（搜索、新建目录）和铅笔按钮自己处理按键：
  // 不挡的话，新建目录时回车会冒泡上来，把当前选中的目录一起折叠掉
  const t = e.target as HTMLElement | null;
  if (t && t !== bodyEl.value && t.closest("input,textarea,button")) return;
  const items = navItems.value;
  if (!items.length) return;
  const at = items.findIndex((it) => it.key === activeKey.value);
  if (at < 0) {
    // 容器刚拿到焦点：先落到第一行，按键本身不当作「移动一格」
    if (["ArrowDown", "ArrowRight", "Enter"].includes(e.key)) {
      e.preventDefault();
      void focusRow(items[0].key);
    }
    return;
  }
  const cur = items[at];
  switch (e.key) {
    case "ArrowDown":
      e.preventDefault();
      void focusRow(items[Math.min(items.length - 1, at + 1)].key);
      break;
    case "ArrowUp":
      e.preventDefault();
      void focusRow(items[Math.max(0, at - 1)].key);
      break;
    case "Home":
      e.preventDefault();
      void focusRow(items[0].key);
      break;
    case "End":
      e.preventDefault();
      void focusRow(items[items.length - 1].key);
      break;
    case "ArrowRight": {
      e.preventDefault();
      if (cur.type === "group" && cur.closed && cur.path) {
        toggle(cur.path);
        break;
      }
      const next = items[at + 1];
      if (next && next.depth > cur.depth) void focusRow(next.key);
      break;
    }
    case "ArrowLeft": {
      e.preventDefault();
      if (cur.type === "group" && !cur.closed && cur.path) {
        toggle(cur.path);
        break;
      }
      // 回父级：往上找第一个层级更浅的行
      for (let j = at - 1; j >= 0; j--) {
        if (items[j].depth < cur.depth) {
          void focusRow(items[j].key);
          break;
        }
      }
      break;
    }
    case "Enter":
      e.preventDefault();
      activate(cur);
      break;
    case "F2":
      if (cur.session) {
        e.preventDefault();
        edit(cur.session);
      }
      break;
  }
}

/** 鼠标点过的行成为键盘起点：点完再用 ↑↓ 是从这一行接着走 */
function markActive(e: MouseEvent) {
  const k = (e.currentTarget as HTMLElement | null)?.dataset?.k;
  if (k) activeKey.value = k;
}

function onHostClick(e: MouseEvent, s: SessionMeta) {
  markActive(e);
  connect(s);
}

function onGroupClick(e: MouseEvent, path: string) {
  markActive(e);
  pickGroup(path);
}

// ---------------------------------------------------------------- 右键菜单

type Menu =
  | { kind: "host"; x: number; y: number; session: SessionMeta }
  | { kind: "group"; x: number; y: number; path: string; count: number; kids: boolean }
  | { kind: "blank"; x: number; y: number };

const menu = ref<Menu | null>(null);
const menuEl = ref<HTMLElement | null>(null);

/** 菜单贴着指针放，但别跑出窗口（按最宽 184 / 最高 210 折算，宁可偏左偏上） */
function spot(x: number, y: number) {
  return {
    x: Math.max(8, Math.min(x, window.innerWidth - 192)),
    y: Math.max(8, Math.min(y, window.innerHeight - 218)),
  };
}

function openHostMenu(e: MouseEvent, s: SessionMeta) {
  markActive(e);
  menu.value = { kind: "host", ...spot(e.clientX, e.clientY), session: s };
}

function openGroupMenu(e: MouseEvent, path: string, count: number, kids: boolean) {
  markActive(e);
  menu.value = { kind: "group", ...spot(e.clientX, e.clientY), path, count, kids };
}

function openBlankMenu(e: MouseEvent) {
  menu.value = { kind: "blank", ...spot(e.clientX, e.clientY) };
}

function closeMenu() {
  menu.value = null;
}

function addrOf(s: SessionMeta): string {
  return `${s.user}@${s.host}${s.port === 22 ? "" : `:${s.port}`}`;
}

async function copyAddr(s: SessionMeta) {
  try {
    await navigator.clipboard.writeText(addrOf(s));
  } catch {
    // 浏览器预览 / 没有剪贴板权限时静默失败：菜单照常关掉，不额外弹提示
  }
}

function hostAction(kind: "connect" | "edit" | "copy" | "star" | "remove") {
  const m = menu.value;
  if (!m || m.kind !== "host") return;
  const s = m.session;
  closeMenu();
  if (kind === "connect") connect(s);
  else if (kind === "edit") edit(s);
  else if (kind === "copy") void copyAddr(s);
  else if (kind === "star") void toggleStar(s.id);
  else
    ask({
      title: `删除会话「${s.name}」？`,
      detail: `${addrOf(s)} · 不可撤销，已存的密码也会一起清掉。`,
      label: "删除",
      run: () => deleteSession(s.id),
    });
}

function groupAction(kind: "child" | "dissolve") {
  const m = menu.value;
  if (!m || m.kind !== "group") return;
  closeMenu();
  if (kind === "child") {
    beginCreate(m.path);
    return;
  }
  // 三种情况说法不同：组里有主机是「解散」，只有空子目录是「删除目录」，连子目录都没有才是「空目录」
  const title = m.count
    ? `解散目录「${m.path}」？`
    : m.kids
      ? `删除目录「${m.path}」？`
      : `删除空目录「${m.path}」？`;
  const detail = m.count
    ? `组内 ${m.count} 台主机退回「未分组」，主机本身不删除。`
    : m.kids
      ? "目录里没有主机，它和下面所有空子目录的记录一起删掉。"
      : "目录里没有主机，只删掉这条目录记录。";
  ask({
    title,
    detail,
    label: m.count ? "解散" : "删除",
    run: () => dissolveGroup(m.path),
  });
}

// ---------------------------------------------------------------- 应用内确认

interface Ask {
  title: string;
  detail: string;
  /** 确认按钮的文案：删除 / 解散 */
  label: string;
  run: () => unknown;
}

const confirmAsk = ref<Ask | null>(null);

function ask(a: Ask) {
  confirmAsk.value = a;
}

async function runAsk() {
  const a = confirmAsk.value;
  confirmAsk.value = null;
  if (a) await a.run();
}

// ---------------------------------------------------------------- 新建分组

const creating = ref(false);
const createText = ref("");
const createParent = ref("");
const createEl = ref<HTMLInputElement | null>(null);

/** 右键目录进来时把父路径定住，输入框里只填最后一段，别让人自己拼 */
function beginCreate(parent = "") {
  closeMenu();
  createParent.value = parent;
  createText.value = "";
  creating.value = true;
  // 输入行固定在内容顶部：滚到别处时右键「新建分组」不该把输入框建在看不见的地方
  if (bodyEl.value) {
    bodyEl.value.scrollTop = 0;
    scrollTop.value = 0;
  }
  void nextTick(() => createEl.value?.focus());
}

async function commitCreate() {
  if (!creating.value) return;
  creating.value = false;
  const leaf = createText.value.trim();
  if (!leaf) return;
  const path = createGroup(createParent.value ? `${createParent.value}/${leaf}` : leaf);
  // 空名或重名时 createGroup 返回空串：静默放弃，不弹错误
  if (!path) return;
  // 新目录的祖先可能是收起的：全展开，不然建完看不见
  const next = new Set(collapsed.value);
  const parts = path.split("/");
  for (let i = 1; i < parts.length; i++) next.delete(parts.slice(0, i).join("/"));
  collapsed.value = next;
  await nextTick();
  void focusRow(`g:${path}`);
}

// ---------------------------------------------------------------- 外部请求聚焦搜索

const searchEl = ref<HTMLInputElement | null>(null);

watch(
  () => store.ui.treeSearchFocus,
  async (want) => {
    if (!want) return;
    store.ui.treeSearchFocus = false;
    await nextTick();
    searchEl.value?.focus();
    searchEl.value?.select();
  }
);

// ---------------------------------------------------------------- 全局收尾

function onDocPointerDown(e: PointerEvent) {
  if (!menu.value) return;
  if (menuEl.value?.contains(e.target as Node)) return;
  closeMenu();
}

/**
 * 菜单开着时的 Esc 只关菜单。
 * 用捕获阶段 + stopPropagation：App 的 Esc 会把窄窗浮层一起收掉，
 * 用户按一下 Esc 不该同时发生两件事。
 */
function onDocKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && menu.value) {
    e.stopPropagation();
    closeMenu();
  }
}

onMounted(() => {
  window.addEventListener("pointerdown", onDocPointerDown, true);
  window.addEventListener("keydown", onDocKeydown, true);
  window.addEventListener("resize", closeMenu);
  window.addEventListener("scroll", closeMenu, true);
  // 视口高度变了（拖分隔条、收左列、窗口缩放）要重算窗口
  measure();
  if (bodyEl.value) {
    ro = new ResizeObserver(measure);
    ro.observe(bodyEl.value);
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("pointerdown", onDocPointerDown, true);
  window.removeEventListener("keydown", onDocKeydown, true);
  window.removeEventListener("resize", closeMenu);
  window.removeEventListener("scroll", closeMenu, true);
  ro?.disconnect();
  ro = null;
});
</script>

<template>
  <div class="ht">
    <div class="ht-head">
      <label class="ht-search">
        <Search :size="12" :stroke-width="1.5" />
        <input
          ref="searchEl"
          v-model="q"
          placeholder="搜索主机…"
          spellcheck="false"
          aria-label="搜索主机"
          @keydown.esc.prevent="q = ''"
          @keydown.down.prevent="jumpIntoTree"
        />
        <button v-if="q" class="ht-clear" title="清空" aria-label="清空" @click="q = ''">
          <X :size="11" :stroke-width="1.5" />
        </button>
      </label>
      <button class="icon-btn" title="新建主机（Ctrl+T）" @click="create">
        <Plus :size="14" :stroke-width="1.5" />
      </button>
    </div>

    <!-- 整块树都是「拖到顶层」的落点：把子目录拖到空白处就升到根级 -->
    <div
      ref="bodyEl"
      class="ht-body"
      data-drop="root"
      role="tree"
      tabindex="0"
      aria-label="会话树"
      @focus="onBodyFocus"
      @keydown="onBodyKeydown"
      @scroll.passive="onBodyScroll"
      @contextmenu.self.prevent="openBlankMenu"
    >
      <!-- 只有视口附近的行真的挂到 DOM 上：spacer 撑出总高度，窗口用 transform 挪 -->
      <div class="ht-spacer" :style="{ height: `${totalH}px` }">
        <!-- 新建分组：就地输入，回车建出来；右键目录进来时父路径已经定住 -->
        <div v-if="creating" class="ht-newgroup">
          <FolderPlus :size="12" :stroke-width="1.5" class="ht-ico" />
          <span v-if="createParent" class="hg-prefix">{{ createParent }}/</span>
          <input
            ref="createEl"
            v-model="createText"
            class="hg-input"
            placeholder="目录名，可用 / 分层"
            spellcheck="false"
            @keydown.enter.prevent="commitCreate"
            @keydown.esc.prevent="creating = false"
            @blur="commitCreate"
          />
        </div>

        <div class="ht-win" :style="{ transform: `translateY(${winTop}px)` }">
          <template v-for="(d, i) in winRows" :key="d.k">
            <!-- 最近连接：结构之外的一条捷径，没有最近记录时整块不出现 -->
            <div
              v-if="d.tag === 'recentGroup'"
              class="ht-row group"
              :class="{ closed: !recentOpen }"
              :data-k="`g:${RECENT_KEY}`"
              role="treeitem"
              tabindex="-1"
              aria-level="1"
              :aria-setsize="dispRows.length"
              :aria-posinset="winStart + i + 1"
              :aria-expanded="recentOpen"
              @click="onGroupClick($event, RECENT_KEY)"
              @contextmenu.prevent.stop
            >
              <ChevronRight class="ht-caret" :size="12" :stroke-width="2" />
              <FolderOpen :size="13" :stroke-width="1.5" class="ht-ico" />
              <span class="ht-name">最近连接</span>
              <span class="ht-count tabular">{{ recent.length }}</span>
            </div>

            <div
              v-else-if="d.tag === 'recentHost'"
              class="ht-row host"
              :class="{ on: store.activeTab === d.session.id }"
              :style="{ paddingLeft: indent(1) }"
              :title="`${d.session.user}@${d.session.host}`"
              :data-k="`r:${d.session.id}`"
              role="treeitem"
              tabindex="-1"
              aria-level="2"
              :aria-setsize="dispRows.length"
              :aria-posinset="winStart + i + 1"
              :aria-selected="store.activeTab === d.session.id"
              @click="onHostClick($event, d.session)"
              @contextmenu.prevent.stop="openHostMenu($event, d.session)"
            >
              <span class="ht-dot" :class="tabState(d.session.id)"></span>
              <OsIcon
                v-if="d.session.kind !== 'local'"
                :os="d.session.os"
                :distro="d.session.osDistro"
                :size="13"
              />
              <Terminal v-else :size="13" :stroke-width="1.5" class="ht-ico" />
              <span class="ht-name">{{ d.session.name }}</span>
              <button class="ht-edit" title="编辑这台主机" @click.stop="edit(d.session)">
                <Pencil :size="12" :stroke-width="1.5" />
              </button>
            </div>

            <div
              v-else
              class="ht-row"
              :class="rowClass(d.row)"
              :style="{ paddingLeft: indent(d.row.depth) }"
              :data-k="d.k"
              :data-drop="d.row.type === 'group' ? 'group' : undefined"
              :data-drop-path="d.row.type === 'group' ? d.row.key : undefined"
              role="treeitem"
              tabindex="-1"
              :aria-level="d.row.depth + 1"
              :aria-setsize="dispRows.length"
              :aria-posinset="winStart + i + 1"
              :aria-expanded="d.row.type === 'group' && d.row.kids ? !d.row.closed : undefined"
              :aria-selected="d.row.type === 'host' ? store.activeTab === d.row.key : undefined"
              :title="
                d.row.type === 'host' && d.row.session
                  ? `${d.row.session.user}@${d.row.session.host}`
                  : d.row.label
              "
              @mousedown="
                beginPress(
                  $event,
                  d.row.type === 'host' && d.row.session
                    ? { kind: 'session', id: d.row.session.id, label: d.row.session.name }
                    : { kind: 'group', path: d.row.key }
                )
              "
              @click="
                d.row.type === 'group'
                  ? onGroupClick($event, d.row.key)
                  : d.row.session && onHostClick($event, d.row.session)
              "
              @contextmenu.prevent.stop="
                d.row.type === 'group'
                  ? openGroupMenu($event, d.row.key, d.row.count ?? 0, !!d.row.kids)
                  : d.row.session && openHostMenu($event, d.row.session)
              "
            >
              <template v-if="d.row.type === 'group'">
                <ChevronRight v-if="d.row.kids" class="ht-caret" :size="12" :stroke-width="2" />
                <span v-else class="ht-caret-gap"></span>
                <Folder
                  v-if="d.row.closed || !d.row.kids"
                  :size="13"
                  :stroke-width="1.5"
                  class="ht-ico"
                />
                <FolderOpen v-else :size="13" :stroke-width="1.5" class="ht-ico" />
                <span class="ht-name">{{ d.row.label }}</span>
                <span v-if="d.row.count" class="ht-count tabular">{{ d.row.count }}</span>
              </template>
              <template v-else-if="d.row.session">
                <span class="ht-dot" :class="tabState(d.row.key)"></span>
                <OsIcon
                  v-if="d.row.session.kind !== 'local'"
                  :os="d.row.session.os"
                  :distro="d.row.session.osDistro"
                  :size="13"
                />
                <Terminal v-else :size="13" :stroke-width="1.5" class="ht-ico" />
                <span class="ht-name">{{ d.row.label }}</span>
                <button class="ht-edit" title="编辑这台主机" @click.stop="edit(d.row.session!)">
                  <Pencil :size="12" :stroke-width="1.5" />
                </button>
              </template>
            </div>
          </template>
        </div>
      </div>

      <div v-if="!rows.length" class="ht-empty">
        <Server :size="18" :stroke-width="1.5" />
        <p v-if="searching">没有匹配「{{ q.trim() }}」的主机</p>
        <p v-else>还没有主机</p>
        <button v-if="!searching" class="link" @click="create">新建一台</button>
      </div>
    </div>

    <!-- 右键菜单：贴着指针，点外面 / Esc / 滚动都关 -->
    <div
      v-if="menu"
      ref="menuEl"
      class="ht-menu"
      role="menu"
      :style="{ left: `${menu.x}px`, top: `${menu.y}px` }"
    >
      <template v-if="menu.kind === 'host'">
        <button role="menuitem" @click="hostAction('connect')">
          <Terminal :size="12" :stroke-width="1.5" />连接
        </button>
        <button role="menuitem" @click="hostAction('edit')">
          <Pencil :size="12" :stroke-width="1.5" />编辑…
        </button>
        <button role="menuitem" @click="hostAction('copy')">
          <Copy :size="12" :stroke-width="1.5" />复制地址
        </button>
        <button role="menuitem" @click="hostAction('star')">
          <Star
            :size="12"
            :stroke-width="1.5"
            :fill="menu.session.starred ? 'currentColor' : 'none'"
          />
          {{ menu.session.starred ? "取消星标" : "星标" }}
        </button>
        <div class="hm-sep"></div>
        <button role="menuitem" class="danger" @click="hostAction('remove')">
          <Trash2 :size="12" :stroke-width="1.5" />删除…
        </button>
      </template>

      <template v-else-if="menu.kind === 'group'">
        <button role="menuitem" @click="groupAction('child')">
          <FolderPlus :size="12" :stroke-width="1.5" />新建子分组…
        </button>
        <div class="hm-sep"></div>
        <button role="menuitem" class="danger" @click="groupAction('dissolve')">
          <Trash2 :size="12" :stroke-width="1.5" />{{
            menu.count ? "解散目录…" : menu.kids ? "删除目录…" : "删除空目录…"
          }}
        </button>
      </template>

      <template v-else>
        <button role="menuitem" @click="beginCreate('')">
          <FolderPlus :size="12" :stroke-width="1.5" />新建分组…
        </button>
        <button role="menuitem" @click="create">
          <Plus :size="12" :stroke-width="1.5" />新建主机…
        </button>
      </template>
    </div>

    <!-- 不可撤销的动作先问一句：树里没有别的撤销入口 -->
    <div v-if="confirmAsk" class="ht-confirm">
      <div class="hc-card" @keydown.esc.stop.prevent="confirmAsk = null">
        <p class="hc-title">{{ confirmAsk.title }}</p>
        <p class="hc-detail">{{ confirmAsk.detail }}</p>
        <div class="hc-actions">
          <button class="hc-cancel" @click="confirmAsk = null">取消</button>
          <button class="hc-run" @click="runAsk">{{ confirmAsk.label }}</button>
        </div>
      </div>
    </div>

    <!-- 拖拽跟手标签：WebView2 吞掉原生拖拽，只能自己画 -->
    <div
      v-if="ghost"
      class="ht-ghost"
      :style="{ left: `${ghost.x + 12}px`, top: `${ghost.y + 8}px` }"
    >
      {{ ghost.label }}
    </div>
  </div>
</template>

<style scoped>
.ht {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
  /* 右键菜单与确认卡都靠这张卡片定位 */
  position: relative;
}

.ht-head {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: 0 0 auto;
  height: 34px;
  padding: 0 6px 0 8px;
  border-bottom: 1px solid var(--c-border-subtle);
}

.ht-search {
  display: flex;
  align-items: center;
  gap: 5px;
  flex: 1 1 auto;
  min-width: 0;
  height: 22px;
  padding: 0 6px;
  border: 1px solid transparent;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
  background: var(--c-bg-hover);
}
.ht-search:focus-within {
  border-color: var(--c-accent);
  background: var(--c-bg-surface);
}
.ht-search input {
  flex: 1 1 auto;
  min-width: 0;
  height: 100%;
  border: 0;
  background: transparent;
  font-size: var(--fs-11);
  color: var(--c-text-primary);
}
.ht-search input::placeholder {
  color: var(--c-text-tertiary);
}
.ht-clear {
  display: flex;
  color: var(--c-text-tertiary);
}
.ht-clear:hover {
  color: var(--c-text-primary);
}

.ht-body {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 4px 0 8px;
}
/* 容器自己不做焦点指示：焦点总是马上被交给某一行 */
.ht-body:focus,
.ht-body:focus-visible {
  outline: none;
}

/* 键盘焦点落在行上：用内描边画一圈，不挤动布局 */
.ht-row:focus-visible {
  outline: 2px solid var(--c-accent);
  outline-offset: -2px;
  border-radius: var(--r-xs);
}

/* 虚拟滚动：spacer 撑总高，窗口靠 transform 挪，行本身不参与布局计算 */
.ht-spacer {
  position: relative;
}
.ht-win {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
}

/* 新建分组：一行输入，父路径只读地摆在前面 */
.ht-newgroup {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  display: flex;
  align-items: center;
  gap: 4px;
  height: 24px;
  padding: 0 6px;
  background: var(--c-bg-hover);
}
.hg-prefix {
  flex: 0 0 auto;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.hg-input {
  flex: 1 1 auto;
  min-width: 0;
  height: 18px;
  border: 0;
  border-bottom: 1px solid var(--c-accent);
  background: transparent;
  font-size: var(--fs-11);
  color: var(--c-text-primary);
  outline: none;
}
.hg-input::placeholder {
  color: var(--c-text-tertiary);
}

/* 右键菜单：fixed 贴指针，压在所有面板之上 */
.ht-menu {
  position: fixed;
  z-index: 120;
  min-width: 172px;
  padding: 4px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-md);
  background: var(--c-bg-surface);
  box-shadow: var(--shadow-card);
}
.ht-menu button {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 26px;
  padding: 0 8px;
  border-radius: var(--r-sm);
  font-size: var(--fs-12);
  color: var(--c-text-primary);
  text-align: left;
  white-space: nowrap;
}
.ht-menu button:hover {
  background: var(--c-bg-hover);
}
.ht-menu button.danger {
  color: var(--c-danger);
}
.ht-menu button.danger:hover {
  background: var(--c-danger-soft);
}
.hm-sep {
  height: 1px;
  margin: 4px 6px;
  background: var(--c-border-subtle);
}

/* 确认卡：盖住整棵树的窄条，卡片贴顶部 —— 窄列里垂直居中的卡片会飘在
   大片空白中间，看起来像跟操作无关的提示 */
.ht-confirm {
  position: absolute;
  inset: 0;
  z-index: 130;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 12px;
  background: var(--c-press);
}
.hc-card {
  width: 100%;
  margin-top: 56px;
  padding: 12px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-lg);
  background: var(--c-bg-surface);
  box-shadow: var(--shadow-card);
}
.hc-title {
  margin: 0 0 6px;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.hc-detail {
  margin: 0 0 12px;
  font-size: var(--fs-11);
  line-height: 1.5;
  color: var(--c-text-secondary);
  word-break: break-all;
}
.hc-actions {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}
.hc-cancel,
.hc-run {
  height: 24px;
  padding: 0 10px;
  border-radius: var(--r-sm);
  font-size: var(--fs-11);
}
.hc-cancel {
  color: var(--c-text-secondary);
  background: var(--c-bg-hover);
}
.hc-cancel:hover {
  color: var(--c-text-primary);
}
.hc-run {
  color: #fff;
  background: var(--c-danger);
}
.hc-run:hover {
  filter: brightness(1.06);
}

.ht-row {
  display: flex;
  align-items: center;
  gap: 5px;
  height: 24px;
  /* 缩进由模板按层级算好（indent()），这里只兜默认值 */
  padding-left: 6px;
  padding-right: 4px;
  cursor: default;
  user-select: none;
}
.ht-row:hover {
  background: var(--c-bg-hover);
}
.ht-row.on {
  background: var(--c-accent-soft);
}
.ht-row.on .ht-name {
  color: var(--c-accent);
}
/* 拖到分组上时给个明确落点 */
.ht-row.drop-hot {
  background: var(--c-accent-soft);
  box-shadow: inset 0 0 0 1px var(--c-accent);
}

.ht-caret {
  flex: 0 0 auto;
  color: var(--c-text-tertiary);
  transition: transform var(--dur-fast) var(--ease);
  transform: rotate(90deg);
}
.ht-row.closed .ht-caret {
  transform: rotate(0deg);
}
/* 空目录没有可展开的东西：占住小三角的位置，但别画一个骗人的箭头 */
.ht-caret-gap {
  flex: 0 0 auto;
  width: 12px;
}

.ht-ico {
  flex: 0 0 auto;
  color: var(--c-text-tertiary);
}

.ht-name {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.ht-row.group .ht-name {
  color: var(--c-text-secondary);
}
.ht-row.ungrouped .ht-name,
.ht-row.ungrouped .ht-ico {
  color: var(--c-text-tertiary);
}

.ht-count {
  flex: 0 0 auto;
  font-size: 10px;
  color: var(--c-text-tertiary);
}

/* 小灯：只有「已打开标签」的机器才有，未打开的不占位（不留空点） */
.ht-dot {
  flex: 0 0 auto;
  width: 5px;
  height: 5px;
  margin-left: -1px;
  border-radius: 50%;
  background: transparent;
}
.ht-dot.online {
  background: var(--c-success);
}
.ht-dot.offline {
  background: var(--c-border-strong);
}

/* 编辑按钮只在悬停 / 键盘焦点时出现，平时把宽度留给名字 */
.ht-edit {
  display: none;
  flex: 0 0 auto;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.ht-row:hover .ht-edit,
.ht-row.on .ht-edit {
  display: flex;
}
.ht-edit:hover {
  color: var(--c-accent);
  background: var(--c-bg-surface);
}

.ht-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 24px 12px;
  color: var(--c-text-tertiary);
  font-size: var(--fs-11);
  text-align: center;
}
.ht-empty p {
  margin: 0;
  word-break: break-all;
}

.ht-ghost {
  position: fixed;
  z-index: 80;
  max-width: 180px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  padding: 3px 8px;
  border-radius: var(--r-sm);
  background: var(--c-bg-surface);
  border: 1px solid var(--c-accent);
  box-shadow: var(--shadow-card);
  font-size: var(--fs-11);
  color: var(--c-text-primary);
  pointer-events: none;
}
</style>
