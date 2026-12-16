<script setup lang="ts">
/**
 * 主机库：没有打开任何标签时，工作区显示这张表。
 *
 * 不是"空状态提示"，而是可操作的主机清单 —— 搜索、按分组过滤、点一行直接连。
 * 列表数据就是 store.sessions，与左侧会话树同源，不存在两套。
 */

import { computed, nextTick, ref, watch } from "vue";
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
import { leafName, splitGroup, underGroup } from "../utils/groups";
import { isImeEnter } from "../utils/keyboard";
import type { SessionMeta } from "../types";

const q = ref("");

// 分组树与筛选（filter / 折叠 / 最近连接 / 目录自动回退）
const {
  filter,
  recentSessions,
  recentRank,
  collapsed,
  treeOpen,
  treeRows,
  toggleNode,
  pick,
  filterLabel,
} = useHostTree();

// 指针拖拽移动：主机进目录、目录换父级
const { drag, hoverPath, ghost, beginPress, isClickAfterDrag } = useHostDrag();

/**
 * 应用内确认弹窗。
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

// 分组树就地编辑：新建目录、改名、解散 / 删除空目录
const {
  renaming,
  renameText,
  renameEl,
  beginRename,
  commitRename,
  creating,
  newGroupText,
  newGroupEl,
  beginCreate,
  commitCreate,
  dissolve,
} = useHostGroupEditor({ filter, collapsed, confirmThen });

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

// 上一次拖动结束后的那次 click 只用来收尾，不打开会话 / 不切筛选
function onRowClick(s: SessionMeta) {
  if (isClickAfterDrag()) return;
  openSession(s);
}

function onNodeClick(path: string) {
  if (isClickAfterDrag()) return;
  pick(path);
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

<style scoped src="./hostsBoard.css"></style>
