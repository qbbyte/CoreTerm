<script setup lang="ts">
/**
 * 终端标签的装配层。
 *
 * 这里只负责「把几块拼起来 + 会话配置与表单的双向同步」，具体分四块：
 * - useTerminalInstance：xterm 实例、addon、主题/字体、尺寸
 * - useConnection：连接、断线重连、主机密钥确认
 * - useTerminalMenu / useTerminalSearch：剪贴板、右键菜单、查找
 * - useTerminalDrop：把本地文件拖进来插路径
 *
 * term / fit / search / sessionId / errMsg 是多块共用的可变引用，统一由本组件持有，
 * 各 composable 只拿 ref，避免互相 import 形成环。
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import {
  Download,
  History as HistoryIcon,
  Moon,
  PanelsTopLeft,
  Radio,
  Search,
  Sun,
  X,
} from "lucide-vue-next";
import { save } from "@tauri-apps/plugin-dialog";
import type { SearchAddon } from "@xterm/addon-search";
import type { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";
import {
  type SessionMeta,
  broadcastCandidates,
  broadcastTargets,
  selectBroadcastSibling,
  toggleBroadcast,
  toggleBroadcastTarget,
  deleteCredential,
  deleteKeyPassphrase,
  explain,
  findSessionMeta,
  insertToTerminal,
  loadCredential,
  loadKeyPassphrase,
  saveAdhocAsSession,
  saveCredential,
  saveKeyPassphrase,
  store,
  upsertSession,
} from "../store";
import { errText } from "../utils/error";
import { normalizeEncoding } from "../utils/encoding";
import { localWriteText } from "../api/local";
import { ptyInput } from "../api/ssh";
import { type ConnectForm, useConnection } from "./terminal/useConnection";
import { useTerminalDrop } from "./terminal/useTerminalDrop";
import { useTerminalInstance } from "./terminal/useTerminalInstance";
import { type MenuAction, useTerminalMenu } from "./terminal/useTerminalMenu";
import { useTerminalSearch } from "./terminal/useTerminalSearch";
import { useTerminalSuggest } from "./terminal/useTerminalSuggest";
import TerminalConnectBar from "./terminal/TerminalConnectBar.vue";
import TerminalContextMenu from "./terminal/TerminalContextMenu.vue";
import TerminalDropHint from "./terminal/TerminalDropHint.vue";
import TerminalEmptyState from "./terminal/TerminalEmptyState.vue";
import TerminalFindBar from "./terminal/TerminalFindBar.vue";
import TerminalSuggestGhost from "./terminal/TerminalSuggestGhost.vue";
import TerminalHistPanel from "./terminal/TerminalHistoryPanel.vue";
import HostKeyDialogs from "./terminal/HostKeyDialogs.vue";
import SnippetsPanel from "./terminal/SnippetsPanel.vue";

const props = defineProps<{
  tabId: string;
  active: boolean;
  /** 用哪条会话配置；分屏块复用主标签的配置，默认与 tabId 相同 */
  metaId?: string;
  /** 是否是分屏出来的第二块（工具栏换一套按钮） */
  split?: boolean;
}>();
const emit = defineEmits<{
  (e: "split", dir: "row" | "col"): void;
  (e: "closeSplit"): void;
}>();

const paneRef = ref<HTMLElement>();
const hostRef = ref<HTMLDivElement>();

const term = shallowRef<Terminal | null>(null);
const fit = shallowRef<FitAddon | null>(null);
const search = shallowRef<SearchAddon | null>(null);
/** 当前会话 id，空串表示未连接 */
const sessionId = ref("");
const errMsg = ref("");
/** 命令历史条是否展开（Ctrl+Shift+H） */
const histOpen = ref(false);

const form = ref<ConnectForm>({
  host: "",
  port: 22,
  user: "",
  password: "",
  keyPath: "",
  passphrase: "",
});
/** 是否记住本次密码（写入系统凭据库） */
const remember = ref(false);
/** 是否记住私钥口令（同样进凭据库，但按私钥路径存） */
const rememberPass = ref(false);

const meta = computed<SessionMeta | undefined>(() => {
  const id = props.metaId ?? props.tabId;
  // 三种来源：落盘会话、快速连接的临时会话、本地终端的内存会话
  return findSessionMeta(id);
});

/** 会话配的是私钥 / agent 就切到对应形态，否则走密码 */
const authType = computed<"password" | "key" | "agent">(() => {
  const t = meta.value?.authType;
  if (t === "key" || t === "agent") return t;
  return "password";
});

/** 会话配的终端字符集；没配就是 UTF-8。改了立刻生效，不用重连 */
const encoding = computed(() => normalizeEncoding(meta.value?.encoding));

/** 正在记录的日志文件；空串表示这条会话没在记 */
const logPath = computed(() => store.logs[sessionId.value] ?? "");

/** 快速连接开的临时标签：还没进主机库，工具栏给一个「保存为会话」入口 */
const isAdhoc = computed(
  () => !props.split && !!meta.value && store.adhocSessions.some((s) => s.id === meta.value!.id)
);

function saveAdhoc() {
  if (meta.value) saveAdhocAsSession(meta.value.id);
}

// 连接逻辑先建：它的 onBeforeUnmount 要早于终端 dispose 注册，
// 这样销毁时还能先断开、再往画布写"连接已关闭"
const { busy, pendingKey, mismatch, connect, disconnect, trustAndConnect, forgetAndRetry } =
  useConnection({
    tabId: props.tabId,
    active: () => props.active,
    form,
    authType,
    meta,
    encoding: () => encoding.value,
    remember,
    rememberPass,
    term,
    fit,
    sessionId,
    errMsg,
  });

const { termHot, hotBox, hotCount } = useTerminalDrop({
  hostRef,
  paneRef,
  term,
  isConnected: () => !!sessionId.value,
});

const { searchOpen, searchText, openSearch, closeSearch, findNext, findPrevious } =
  useTerminalSearch({
    search,
    focusTerm: () => term.value?.focus(),
  });

const { menu, openMenu, menuAction, copySelection, pasteFromClipboard } = useTerminalMenu({
  term,
  onError: (msg) => {
    errMsg.value = msg;
  },
  openSearch,
});

// 联想要在终端实例之前建好：实例创建时会把 onLine / takeSuggestion 注册进按键回调
const {
  suffix,
  left,
  top,
  cellH,
  handleKeyLine,
  refresh: refreshSuggest,
  cycle: cycleSuggest,
  count: suggestCount,
  index: suggestIndex,
  current: suggestCurrent,
  take,
  clear: clearSuggest,
} = useTerminalSuggest({
  hostRef,
  term,
  isActive: () => props.active,
  sessionId: () => sessionId.value,
});

const suggestFont = computed(() => `"${store.ui.termFont.family}",Consolas,ui-monospace,monospace`);

/** 当前候选的说明：右下角淡字，只在联想出现时挂上去 */
const suggestNote = computed(() => (suffix.value ? explain(suggestCurrent.value) : ""));

const { isDark, toggleTheme, refit } = useTerminalInstance({
  hostRef,
  refs: { term, fit, search },
  isActive: () => props.active,
  getSessionId: () => sessionId.value,
  onCopy: () => void copySelection(),
  onPaste: () => void pasteFromClipboard(),
  onOpenSearch: openSearch,
  onError: (msg) => {
    errMsg.value = msg;
  },
  onLine: handleKeyLine,
  takeSuggestion: take,
  cycleSuggestion: cycleSuggest,
  onScroll: clearSuggest,
  onRender: refreshSuggest,
  onHistory: () => {
    histOpen.value = !histOpen.value;
  },
});

// 会话配置变了就回填表单；已连上的会话不能被覆盖
watch(
  () => meta.value,
  async (m) => {
    if (sessionId.value) return;
    form.value.host = m?.host ?? "";
    form.value.user = m?.user ?? "";
    form.value.port = m?.port ?? 22;
    const prevKey = form.value.keyPath;
    form.value.keyPath = m?.keyPath ?? "";
    remember.value = !!m?.savePassword;
    // 换了密钥就丢掉旧口令，后面按新路径重新取
    if (form.value.keyPath !== prevKey) {
      form.value.passphrase = "";
      rememberPass.value = false;
    }
    // 已托管的密码直接回填，省得每次手输；密钥 / agent 认证下这是两步认证的第二因子
    form.value.password = "";
    if (m?.savePassword) {
      const saved = await loadCredential(m);
      if (saved && !sessionId.value) form.value.password = saved;
    }
    // 私钥口令按密钥路径托管：同一把密钥换个会话也能自动回填
    if ((m?.authType ?? "password") === "key" && m?.keyPath && !form.value.passphrase) {
      const saved = await loadKeyPassphrase(m.keyPath);
      if (saved && !sessionId.value) {
        form.value.passphrase = saved;
        rememberPass.value = true;
      }
    }
  },
  { immediate: true }
);

/** 点钥匙：切换"记住密码"，并同步到会话配置（重启仍生效） */
async function toggleRemember() {
  const m = meta.value;
  if (!m) return;
  const next = !remember.value;
  remember.value = next;
  try {
    if (next) {
      if (form.value.password) await saveCredential(m, form.value.password);
    } else {
      await deleteCredential(m);
    }
    await upsertSession({ ...m, savePassword: next });
  } catch (e) {
    errMsg.value = errText(e, "保存失败");
  }
}

/** 点钥匙：切换"记住私钥口令"，条目按私钥路径存，不写会话配置 */
async function toggleRememberPass() {
  const keyPath = form.value.keyPath.trim();
  if (!keyPath) {
    errMsg.value = "先选择私钥文件，才能保存口令";
    return;
  }
  const next = !rememberPass.value;
  rememberPass.value = next;
  try {
    if (next) {
      if (form.value.passphrase) await saveKeyPassphrase(keyPath, form.value.passphrase);
      // 口令还是空的（无口令密钥）：不该显示"已记住"
      if (!form.value.passphrase) rememberPass.value = false;
    } else {
      await deleteKeyPassphrase(keyPath);
    }
  } catch (e) {
    errMsg.value = errText(e, "保存私钥口令失败");
  }
}

/** 正在导出日志：按钮转圈用 */
const exporting = ref(false);

/**
 * 把回滚缓冲导出成纯文本。
 *
 * 不用序列化插件：导出的目的是"事后能搜、能贴进 issue"，ANSI 颜色只会变成噪声。
 */
async function exportLog() {
  if (exporting.value) return;
  const t = term.value;
  if (!t) return;
  errMsg.value = "";

  const buf = t.buffer.active;
  const lines: string[] = [];
  for (let i = 0; i < buf.length; i += 1) {
    const line = buf.getLine(i);
    lines.push(line ? line.translateToString(true) : "");
  }
  while (lines.length && !lines[lines.length - 1].trim()) lines.pop();
  if (!lines.length) {
    errMsg.value = "终端里还没有内容可以导出";
    return;
  }

  const stamp = new Date().toISOString().replace(/[-:]/g, "").replace("T", "-").slice(0, 15);
  exporting.value = true;
  try {
    const path = await save({
      defaultPath: `coreterm-${stamp}.log`,
      filters: [{ name: "日志", extensions: ["log", "txt"] }],
    });
    if (typeof path !== "string") return;
    await localWriteText(path, `${lines.join("\n")}\n`);
  } catch (e) {
    errMsg.value = errText(e, "导出失败");
  } finally {
    exporting.value = false;
  }
}

/** 当前实际会收到输入的广播目标数（只算勾选且在线的） */
const broadcastCount = computed(() => broadcastTargets(sessionId.value).length);
/** 可选目标清单：除当前终端外的已连接会话 */
const bcastCandidates = computed(() => broadcastCandidates(sessionId.value));
/** 目标勾选面板是否展开 */
const bcastOpen = ref(false);
/** 当前有没有同一标签的另一块分屏可作广播目标 */
const bcastHasSibling = computed(() => {
  const key = Object.entries(store.conns).find(([, c]) => c.sessionId === sessionId.value)?.[0];
  if (!key) return false;
  const base = key.split("#")[0] ?? key;
  const sibling = key.endsWith("#split") ? base : `${base}#split`;
  return !!store.conns[sibling]?.sessionId;
});

// 目标全被取消或目标断开后自动关广播，避免“开着但没人收”的错觉和误触
watch(broadcastCount, (n) => {
  if (store.ui.broadcast && n === 0) store.ui.broadcast = false;
});

function selectSiblingTarget() {
  selectBroadcastSibling(sessionId.value);
}

/** 分屏方向下拉：一个按钮收两种方向，工具栏留给真正高频的四项 */
const splitMenu = ref(false);

function doSplit(dir: "row" | "col") {
  splitMenu.value = false;
  emit("split", dir);
}

/** 右键菜单里属于面板级开关的两项，不经过 useTerminalMenu */
function onMenuAction(action: MenuAction) {
  if (action === "history") {
    menu.value = null;
    histOpen.value = !histOpen.value;
    return;
  }
  if (action === "snippets") {
    menu.value = null;
    store.ui.snippetsOpen = !store.ui.snippetsOpen;
    term.value?.focus();
    return;
  }
  if (action === "broadcast") {
    menu.value = null;
    if (!store.ui.broadcast && !bcastCandidates.value.length) return;
    toggleBroadcast(sessionId.value);
    bcastOpen.value = store.ui.broadcast;
    term.value?.focus();
    return;
  }
  menuAction(action);
}

/** 历史条：插入不执行 */
function useHistory(cmd: string) {
  histOpen.value = false;
  insertToTerminal(cmd);
  term.value?.focus();
}

/** 历史条：插入并回车。等插入落地再发回车，避免两条命令抢同一个通道 */
async function runHistory(cmd: string) {
  histOpen.value = false;
  insertToTerminal(cmd);
  await nextTick();
  const id = sessionId.value;
  if (id) ptyInput(id, "\r").catch(() => {});
}

/** 开关历史条：终端的按键回调只在终端有焦点时生效，所以再挂一个窗口级兜底 */
function toggleHistory() {
  histOpen.value = !histOpen.value;
  if (!histOpen.value) term.value?.focus();
}

function onWindowKey(e: KeyboardEvent) {
  if (!props.active) return;
  if (!(e.ctrlKey || e.metaKey) || !e.shiftKey || e.code !== "KeyH") return;
  // 历史条自己的输入框里也允许用这个键收起，其余输入框不抢
  const el = e.target as HTMLElement | null;
  if (el && el.tagName === "INPUT" && !el.classList.contains("hist-input")) return;
  e.preventDefault();
  toggleHistory();
}

onMounted(() => window.addEventListener("keydown", onWindowKey, true));
onBeforeUnmount(() => window.removeEventListener("keydown", onWindowKey, true));

// 快速连接的临时标签：凭据库里没有密码时，把焦点直接按到密码框，
// 输完回车就走。许可在 quickConnect 里只发给能自动连的会话，这里不抢那种情况。
onMounted(async () => {
  await nextTick();
  if (store.ui.quickFocus !== props.tabId) return;
  store.ui.quickFocus = "";
  paneRef.value?.querySelector<HTMLInputElement>(".f-pwd")?.focus();
});

// 切回该标签时容器才有真实尺寸，必须等 DOM 更新完再 fit
watch(
  () => props.active,
  async (on) => {
    if (!on) return;
    await refit();
    term.value?.focus();
  }
);
</script>

<template>
  <section ref="paneRef" class="pane" :class="{ 'theme-dark': isDark }">
    <div class="panel-toolbar">
      <span class="panel-title">
        终端 · {{ meta?.name ?? "会话已删除" }}<span v-if="split" class="split-tag">分屏</span>
        <span v-if="logPath" class="log-tag" :title="`正在记录终端输出：${logPath}`">录制中</span>
      </span>
      <span class="sep"></span>
      <button class="btn-ghost btn-tiny" :disabled="!sessionId" @click="disconnect">断开</button>
      <button
        v-if="isAdhoc"
        class="btn-ghost btn-tiny"
        title="把这条快速连接的临时标签保存进主机库"
        @click="saveAdhoc"
      >
        保存为会话
      </button>
      <span class="grow"></span>
      <button
        class="icon-btn"
        :class="{ 'icon-on': histOpen }"
        title="命令历史（Ctrl+Shift+H）"
        @click="toggleHistory"
      >
        <HistoryIcon :size="13" :stroke-width="1.5" />
      </button>
      <button class="icon-btn" title="查找（Ctrl+F）" @click="openSearch">
        <Search :size="13" :stroke-width="1.5" />
      </button>
      <button
        class="icon-btn"
        title="导出终端日志"
        :disabled="!term || exporting"
        @click="exportLog"
      >
        <Download :size="13" :stroke-width="1.5" />
      </button>
      <!-- 分屏收成一个按钮：点开再选方向，工具栏不用为两种方向各占一格 -->
      <button v-if="split" class="icon-btn" title="关闭分屏" @click="emit('closeSplit')">
        <X :size="13" :stroke-width="1.5" />
      </button>
      <div v-else class="split-wrap">
        <button class="icon-btn" title="分屏" @click="splitMenu = !splitMenu">
          <PanelsTopLeft :size="13" :stroke-width="1.5" />
        </button>
        <template v-if="splitMenu">
          <div class="split-mask" @click="splitMenu = false"></div>
          <div class="split-pop">
            <button @click="doSplit('row')">左右分屏</button>
            <button @click="doSplit('col')">上下分屏</button>
          </div>
        </template>
      </div>
      <button
        class="icon-btn"
        :title="isDark ? '切换为浅色终端' : '切换为深色终端'"
        @click="toggleTheme"
      >
        <component :is="isDark ? Sun : Moon" :size="13" :stroke-width="1.5" />
      </button>
    </div>

    <TerminalConnectBar
      :form="form"
      :auth-type="authType"
      :remember="remember"
      :remember-pass="rememberPass"
      :busy="busy"
      :hidden="!!sessionId"
      :local-shell="meta?.kind === 'local' ? (meta.name ?? '') : ''"
      :container-label="
        meta?.kind === 'container'
          ? `容器 · ${meta.containerName ?? meta.name}${
              meta.containerHostName ? ` @ ${meta.containerHostName}` : ''
            }`
          : ''
      "
      @connect="connect()"
      @toggle-remember="toggleRemember"
      @toggle-remember-pass="toggleRememberPass"
    />

    <div v-if="errMsg" class="err-bar">
      <span class="ellipsis">{{ errMsg }}</span>
      <button class="err-close" title="关闭" @click="errMsg = ''">×</button>
    </div>

    <!-- 广播开着必须一眼能看见：这一条一旦忽略，命令会落到多台机器上 -->
    <div v-if="store.ui.broadcast" class="bcast-wrap">
      <div class="bcast-bar">
        <Radio :size="11" :stroke-width="2" />
        <span>广播模式：发往另外 {{ broadcastCount }} 条连接</span>
        <span class="grow"></span>
        <button class="bcast-more" @click="bcastOpen = !bcastOpen">
          目标 {{ broadcastCount }}/{{ bcastCandidates.length }}
        </button>
        <button
          class="bcast-off"
          @click="
            store.ui.broadcast = false;
            bcastOpen = false;
          "
        >
          关闭
        </button>
      </div>
      <div v-if="bcastOpen" class="bcast-panel">
        <div class="bcast-panel-head">
          <span>勾选广播目标</span>
          <button
            class="bcast-sibling"
            :disabled="!bcastHasSibling"
            title="只发给同一标签分屏的另一块终端"
            @click="selectSiblingTarget"
          >
            仅当前分屏
          </button>
        </div>
        <p v-if="!bcastCandidates.length" class="bcast-empty">没有其它已连接会话</p>
        <label v-for="c in bcastCandidates" :key="c.key" class="bcast-row">
          <input
            type="checkbox"
            :checked="store.ui.broadcastSelected.includes(c.key)"
            @change="toggleBroadcastTarget(c.key)"
          />
          <span class="bcast-name ellipsis">{{ c.name }}</span>
          <span v-if="c.group" class="bcast-group ellipsis">{{ c.group }}</span>
        </label>
      </div>
    </div>

    <TerminalFindBar
      v-if="searchOpen"
      v-model="searchText"
      @next="findNext"
      @prev="findPrevious"
      @close="closeSearch"
    />

    <!-- 命令历史：贴着终端底部展开，选完就在当前提示符里改参数 -->
    <TerminalHistPanel
      v-if="histOpen"
      @pick="useHistory"
      @run="runHistory"
      @close="histOpen = false"
    />

    <div ref="hostRef" class="term-host" @contextmenu="openMenu">
      <!-- 联想尾巴：绝对定位叠在终端上，只在有建议时出现 -->
      <TerminalSuggestGhost
        v-if="suffix"
        :left="left"
        :top="top"
        :height="cellH"
        :text="suffix"
        :font-family="suggestFont"
        :font-size="store.ui.termFont.size"
        :dark="isDark"
        :count="suggestCount"
        :index="suggestIndex"
      />
      <!-- 说明贴在右下角：绝对定位，不参与布局，不会让终端重新 fit -->
      <span v-if="suggestNote" class="suggest-note" :class="{ 'is-dark': isDark }">{{
        suggestNote
      }}</span>
    </div>

    <!-- 拖文件到终端：松手把本地绝对路径粘到提示符后 -->
    <TerminalDropHint v-if="termHot" :top="hotBox.top" :height="hotBox.height" :count="hotCount" />

    <!-- 右键菜单：复制走系统剪贴板，粘贴尊重远端 bracketed paste -->
    <TerminalContextMenu
      v-if="menu"
      :menu="menu"
      :connected="!!sessionId"
      @close="menu = null"
      @action="onMenuAction"
    />

    <!-- 空状态：本标签尚未连接（本地终端启动中不显示，避免闪一句"去连接"） -->
    <TerminalEmptyState
      v-if="!sessionId && meta?.kind !== 'local' && meta?.kind !== 'container'"
      :has-meta="!!meta"
    />

    <!-- 首次连接 TOFU 确认 / 指纹变化阻断 -->
    <HostKeyDialogs
      :pending-key="pendingKey"
      :mismatch="mismatch"
      @dismiss-key="pendingKey = null"
      @trust="trustAndConnect"
      @dismiss-mismatch="mismatch = null"
      @forget="forgetAndRetry"
    />

    <!-- 快捷命令面板：面板本身是全局单例，只由可见的那块终端渲染 -->
    <SnippetsPanel v-if="active && store.ui.snippetsOpen" />
  </section>
</template>
