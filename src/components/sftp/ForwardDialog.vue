<script setup lang="ts">
/**
 * 端口转发面板：本地转发（`-L`）、动态转发（`-D`，SOCKS5）、远程转发（`-R`）。
 *
 * 规则真正跑在 Rust 侧（监听端口也在那边），这里只收集参数和展示结果；
 * 任何操作之后都整体重拉一次列表，不自己猜列表该怎么变。
 *
 * `-R` 与另外两种方向相反：监听开在远端，连进来的流量回到本机 —— 面板里
 * 把地址标签跟着类型换掉，免得用户按"本地地址"填了远端端口。
 */
import { computed, onMounted, ref, watch } from "vue";
import {
  ArrowRightLeft,
  CircleStop,
  LoaderCircle,
  Maximize2,
  Plus,
  Star,
  TriangleAlert,
  X,
} from "lucide-vue-next";
import type { ForwardKind, ForwardRule } from "../../types";
import { isImeEnter } from "../../utils/keyboard";
import {
  bookmarkOf,
  forwardKindLabel,
  forwardLabel,
  isBookmarked,
  refreshForwards,
  removeBookmark,
  sameRule,
  savedForwards,
  saveForwards,
  setBookmarkAuto,
  startForward,
  stopForward,
  store,
  toggleBookmark,
} from "../../store";
import type { ForwardBookmark } from "../../stores/persist";
import { errText } from "../../utils/error";
import ModalDialog from "../common/ModalDialog.vue";

const props = defineProps<{
  /** 作为工具面板的一页内嵌时，不弹遮罩、不做 Teleport、不接管 Esc */
  embedded?: boolean;
}>();

/** 表单值存在 store.ui.forwardDraft 里：切页签会卸载组件，放本地 ref 会丢 */
const draft = computed(() => store.ui.forwardDraft);
const kind = computed({
  get: () => draft.value.kind,
  set: (v: ForwardKind) => (draft.value.kind = v),
});
const bindHost = computed({
  get: () => draft.value.bindHost,
  set: (v: string) => (draft.value.bindHost = v),
});
const bindPort = computed({
  get: () => draft.value.bindPort,
  set: (v: number | null) => (draft.value.bindPort = v),
});
const destHost = computed({
  get: () => draft.value.destHost,
  set: (v: string) => (draft.value.destHost = v),
});
const destPort = computed({
  get: () => draft.value.destPort,
  set: (v: number | null) => (draft.value.destPort = v),
});
/** 顺带存进会话，下次连接自动开 */
const persist = ref(false);
const busy = ref(false);
const stopping = ref("");
const err = ref("");
/** 按规则 id 记录的停止失败：只标红那一行，不把整块表单的错误条占满 */
const stopErr = ref<Record<string, string>>({});

const connected = computed(() => !!store.conn.sessionId);
/** 规则挂在当前选中的会话标签上；没有标签就没法存 */
const sessionId = computed(() => store.activeId);
const saved = computed(() => savedForwards(sessionId.value));

/** 端口只认 1–65535 的整数：交给 Rust 之前先挡掉，报错才有具体原因 */
function portOk(v: number | null) {
  const n = Number(v);
  return Number.isInteger(n) && n >= 1 && n <= 65535;
}
/** 正在跑的同一条规则：重复提交只会走一圈后端再报错，不如本地先说清 */
const runningSame = computed(() => {
  const probe: ForwardRule = {
    id: "",
    kind: kind.value,
    bindHost: bindHost.value.trim() || "127.0.0.1",
    bindPort: Number(bindPort.value) || 0,
    destHost: "",
    destPort: 0,
  };
  return store.forwards.some((f) => sameRule(f, probe));
});

const isRemote = computed(() => kind.value === "remote");
const bindLabel = computed(() => (isRemote.value ? "远端地址" : "本地地址"));
const bindPortLabel = computed(() => (isRemote.value ? "远端端口" : "本地端口"));
const destLabel = computed(() => (isRemote.value ? "本机目标" : "目标主机"));
const destPortLabel = computed(() => (isRemote.value ? "本机端口" : "目标端口"));

/** 收藏项 → 展示文案：收藏里没有运行期 id，补一个空串走同一套 formatter */
function bookmarkLabel(b: ForwardBookmark) {
  return forwardLabel({
    id: "",
    kind: b.kind,
    bindHost: b.bindHost,
    bindPort: b.bindPort,
    destHost: b.destHost,
    destPort: b.destPort,
  });
}

function toggleAuto(b: ForwardBookmark, on: boolean) {
  setBookmarkAuto(b, on);
  if (!on || !connected.value) return;
  const asRule: ForwardRule = {
    id: "",
    kind: b.kind,
    bindHost: b.bindHost,
    bindPort: b.bindPort,
    destHost: b.destHost,
    destPort: b.destPort,
  };
  // 刚勾上且当前已经连着：立刻开一次，不必等下次连接
  if (store.forwards.some((f) => sameRule(f, asRule))) return;
  const { id: _drop, ...rest } = asRule;
  void startForward(rest).catch((e: unknown) => {
    err.value = errText(e, "开启收藏的转发失败");
  });
}

function close() {
  store.forwardOpen = false;
}

/** 点规则行 = 把这四条参数抄回下面的表单，改个端口就能再开一条 */
function fillFrom(f: ForwardRule) {
  kind.value = f.kind;
  bindHost.value = f.bindHost;
  bindPort.value = f.bindPort;
  destHost.value = f.destHost;
  destPort.value = f.destPort || null;
  err.value = "";
}

// 备注 / 地址里可能有中文：组词回车只选词，不提交新建
function onFormEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  void submit();
}

async function submit() {
  if (busy.value || !connected.value) return;
  err.value = "";
  if (!portOk(bindPort.value)) {
    err.value = isRemote.value
      ? "远端端口要填 1–65535 的整数"
      : "本地端口要填 1–65535 的整数";
    return;
  }
  if (kind.value !== "dynamic" && (!destHost.value.trim() || !destPort.value)) {
    err.value = isRemote.value ? "本机目标与端口都要填" : "目标主机与目标端口都要填";
    return;
  }
  if (kind.value !== "dynamic" && !portOk(destPort.value)) {
    err.value = isRemote.value
      ? "本机端口要填 1–65535 的整数"
      : "目标端口要填 1–65535 的整数";
    return;
  }
  if (runningSame.value) {
    err.value = "这条转发已经在跑了，先停掉再重新开";
    return;
  }

  busy.value = true;
  try {
    const created = await startForward({
      kind: kind.value,
      bindHost: bindHost.value.trim() || "127.0.0.1",
      bindPort: Number(bindPort.value),
      destHost: kind.value === "dynamic" ? "" : destHost.value.trim(),
      destPort: kind.value === "dynamic" ? 0 : Number(destPort.value),
    });
    if (persist.value) {
      // 勾「加入收藏，连上就开」：跨会话生效，不再只写进当前会话
      if (!isBookmarked(created)) toggleBookmark(created);
      const b = bookmarkOf(created);
      if (b) setBookmarkAuto(b, true);
      persist.value = false;
    }
  } catch (e) {
    err.value = errText(e, "开启转发失败");
  } finally {
    busy.value = false;
  }
}

async function stop(id: string) {
  stopping.value = id;
  err.value = "";
  clearStopErr(id);
  try {
    await stopForward(id);
    clearStopErr(id);
  } catch (e) {
    // 规则还在列表里，行上标红 + 图标 title 说明原因，点一次就是重试
    stopErr.value[id] = errText(e, "停止转发失败");
  } finally {
    stopping.value = "";
  }
}

function clearStopErr(id: string) {
  if (!(id in stopErr.value)) return;
  delete stopErr.value[id];
}

async function removeSaved(index: number) {
  if (!sessionId.value) return;
  err.value = "";
  try {
    await saveForwards(
      sessionId.value,
      saved.value.filter((_, i) => i !== index)
    );
  } catch (e) {
    err.value = errText(e, "删除保存的规则失败");
  }
}

/**
 * 同一份内容有两种形态：浮窗（外面套遮罩）与工具面板里的一页（不弹遮罩）。
 * 浮窗形态把外壳交给 ModalDialog，但卡片仍由下面的 `.fw` 自己画 —— 它同时是
 * 内嵌形态的容器，一份 DOM 只能挂一次卡片，所以传 `card: false`。
 */
const shell = computed(() =>
  props.embedded
    ? { class: "fw-embed" }
    : {
        open: true,
        teleport: true,
        card: false,
        noContextMenu: true,
        zIndex: 120,
        onClose: close,
      }
);

// 切标签等于换了另一条连接，列表要跟着换
watch(
  () => store.conn.sessionId,
  () => {
    err.value = "";
    // 换会话等于换了一份列表，上一台的失败行没有意义了
    stopErr.value = {};
    void refreshForwards();
  }
);

onMounted(() => {
  void refreshForwards();
});
</script>

<template>
  <component :is="embedded ? 'div' : ModalDialog" v-bind="shell">
      <div
        class="fw"
        :class="{ 'modal-card modal-card-glass': !embedded, 'fw-inline': embedded }"
        role="dialog"
        :aria-modal="!embedded"
        aria-label="端口转发"
        @contextmenu.prevent
      >
        <header class="fw-head">
          <ArrowRightLeft :size="14" :stroke-width="1.5" />
          <span class="fw-title">端口转发</span>
          <span class="fw-sub mono ellipsis">{{ store.conn.banner || "未连接" }}</span>
          <span class="grow"></span>
          <button
            v-if="embedded"
            class="fw-x"
            title="浮到独立窗口（面板窄时看得更全）"
            @click="store.forwardOpen = true"
          >
            <Maximize2 :size="13" :stroke-width="1.5" />
          </button>
          <button v-if="!embedded" class="fw-x" title="关闭（Esc）" @click="close">
            <X :size="14" :stroke-width="1.5" />
          </button>
        </header>

        <div class="fw-body">
          <p v-if="!connected" class="fw-hint">
            转发要跑在已有连接上，先连一台主机；下面的表单可以先填好。
          </p>

          <ul v-if="store.forwards.length" class="fw-list">
            <li
              v-for="f in store.forwards"
              :key="f.id"
              class="fw-item"
              :class="{ 'is-failed': stopErr[f.id] }"
              :title="
                stopErr[f.id]
                  ? `${forwardLabel(f)}\n${stopErr[f.id]}\n点一下把这四条参数抄回表单`
                  : `${forwardLabel(f)}\n点一下把这四条参数抄回表单`
              "
              @click="fillFrom(f)"
            >
              <span class="fw-kind" :class="f.kind">{{
                forwardKindLabel(f.kind)
              }}</span>
              <span class="fw-rule mono ellipsis">{{ forwardLabel(f) }}</span>
              <span
                v-if="stopErr[f.id]"
                class="fw-fail"
                role="img"
                :aria-label="stopErr[f.id]"
                :title="stopErr[f.id]"
              >
                <TriangleAlert :size="12" :stroke-width="1.5" />
              </span>
              <button
                class="fw-keep"
                :class="{ on: isBookmarked(f) }"
                :title="
                  isBookmarked(f)
                    ? '从全局收藏里移除'
                    : '加入全局收藏（跨会话，可在下面勾选连上就开）'
                "
                @click.stop="toggleBookmark(f)"
              >
                <Star :size="12" :stroke-width="1.5" />
              </button>
              <button
                class="fw-stop"
                title="停止这条转发（规则保留，可再点开始转发）"
                :disabled="stopping === f.id"
                @click.stop="stop(f.id)"
              >
                <LoaderCircle
                  v-if="stopping === f.id"
                  :size="12"
                  :stroke-width="1.5"
                  class="fw-spin"
                />
                <CircleStop v-else :size="12" :stroke-width="1.5" />
              </button>
            </li>
          </ul>
          <p v-else-if="connected" class="fw-empty">
            还没有转发规则，填下面的表单开一条。
          </p>

          <div v-if="store.ui.forwardBookmarks.length" class="fw-saved">
            <div class="fw-saved-head">
              全局收藏
              <span class="fw-saved-n">{{ store.ui.forwardBookmarks.length }}</span>
              <span class="fw-saved-tip">勾选「连上开」后，任何连接建立都会尝试开一次</span>
            </div>
            <ul class="fw-list">
              <li
                v-for="b in store.ui.forwardBookmarks"
                :key="`${b.kind}-${b.bindHost}-${b.bindPort}`"
              >
                <label class="fw-auto" :title="b.auto ? '已设为连上就开' : '连上不自动开启'">
                  <input
                    type="checkbox"
                    :checked="b.auto"
                    @change="toggleAuto(b, ($event.target as HTMLInputElement).checked)"
                  />
                  <span>连上开</span>
                </label>
                <span class="fw-kind" :class="b.kind">{{ forwardKindLabel(b.kind) }}</span>
                <span class="fw-rule mono ellipsis">{{ bookmarkLabel(b) }}</span>
                <button class="fw-stop" title="从收藏里移除" @click="removeBookmark(b)">
                  <X :size="12" :stroke-width="1.5" />
                </button>
              </li>
            </ul>
          </div>

          <div v-if="sessionId && saved.length" class="fw-saved">
            <div class="fw-saved-head">
              下次连接自动开启
              <span class="fw-saved-n">{{ saved.length }}</span>
            </div>
            <ul class="fw-list">
              <li v-for="(r, i) in saved" :key="`${r.kind}-${r.bindHost}-${r.bindPort}`">
                <span class="fw-kind" :class="r.kind">{{ forwardKindLabel(r.kind) }}</span>
                <span class="fw-rule mono ellipsis">{{ forwardLabel(r) }}</span>
                <button class="fw-stop" title="从会话里删掉这条规则" @click="removeSaved(i)">
                  <X :size="12" :stroke-width="1.5" />
                </button>
              </li>
            </ul>
          </div>

          <div class="fw-form" @keydown.enter="onFormEnter">
            <div class="fw-seg">
              <button :class="{ on: kind === 'local' }" @click="kind = 'local'">
                本地 -L
              </button>
              <button :class="{ on: kind === 'dynamic' }" @click="kind = 'dynamic'">
                动态 -D
              </button>
              <button :class="{ on: kind === 'remote' }" @click="kind = 'remote'">
                远程 -R
              </button>
            </div>

            <div class="fw-fields">
              <div class="fw-row">
                <label class="fw-field grow">
                  <span class="fw-label">{{ bindLabel }}</span>
                  <input v-model="bindHost" class="fw-input mono" spellcheck="false" />
                </label>
                <label class="fw-field port">
                  <span class="fw-label">{{ bindPortLabel }}</span>
                  <input
                    v-model.number="bindPort"
                    class="fw-input mono tabular"
                    placeholder="8080"
                    spellcheck="false"
                  />
                </label>
              </div>

              <div v-if="kind !== 'dynamic'" class="fw-row">
                <label class="fw-field grow">
                  <span class="fw-label">{{ destLabel }}</span>
                  <input
                    v-model="destHost"
                    class="fw-input mono"
                    placeholder="127.0.0.1"
                    spellcheck="false"
                  />
                </label>
                <label class="fw-field port">
                  <span class="fw-label">{{ destPortLabel }}</span>
                  <input
                    v-model.number="destPort"
                    class="fw-input mono tabular"
                    placeholder="3306"
                    spellcheck="false"
                  />
                </label>
              </div>
            </div>
            <p v-if="kind === 'dynamic'" class="fw-tip">
              开好后把应用代理指向
              <code class="mono">socks5://127.0.0.1:{{ bindPort || 1080 }}</code>
            </p>
            <p v-else-if="kind === 'remote'" class="fw-tip">
              任何连到远端
              <code class="mono">{{ bindHost || "127.0.0.1" }}:{{ bindPort || 9000 }}</code>
              的流量，都会经这条 SSH 转到本机
              <code class="mono">{{ destHost || "127.0.0.1" }}:{{ destPort || 3000 }}</code>
            </p>

            <p v-if="err" class="fw-err">{{ err }}</p>

            <div class="fw-actions">
              <button
                class="fw-btn primary"
                :disabled="!connected || busy"
                :title="!connected ? '先连接一台主机' : '开始转发（Enter）'"
                @click="submit"
              >
                <LoaderCircle
                  v-if="busy"
                  :size="12"
                  :stroke-width="1.5"
                  class="fw-spin"
                />
                <Plus v-else :size="12" :stroke-width="1.5" />
                <span>{{ busy ? "开启中…" : "开始转发" }}</span>
              </button>
              <span class="grow"></span>
              <label class="fw-persist">
                <input v-model="persist" type="checkbox" />
                <span>加入收藏，连上就开</span>
              </label>
            </div>
            <span class="fw-note">
              默认只监听回环地址；填 0.0.0.0 会把端口暴露到对应机器的所有网卡
            </span>
          </div>
        </div>
      </div>
  </component>
</template>

<style scoped>
/* 内嵌进工具面板时：不占屏幕、不吃遮罩、贴着面板边。
   这里的关键不是装饰，而是把「一行两列」从 flex 换成 grid：flex 下输入框的
   固有宽度会把行撑到 max-content，端口那列直接被顶到面板外（弹窗 520px 时
   看不出，拖进 300~500px 的右栏就露馅）。grid 用 minmax(0, 1fr) 明说可以缩。 */
.fw-embed {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  min-height: 0;
}
/* 选择器必须写成 `.fw.fw-inline`：`.fw` 基础块在本文件更靠后，
   单类名的 `.fw-inline` 与它特异性相同、会被 `width: 520px` 反压回去，
   面板里就变成一张 520px 的浮卡，右侧整片空着。双类名才是稳定覆盖。 */
.fw.fw-inline {
  width: 100%;
  max-width: none;
  min-width: 0;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  border-radius: 0;
  background: transparent;
  -webkit-backdrop-filter: none;
  backdrop-filter: none;
  box-shadow: none;
  /* 容器查询基准在 .fw 基础块里，两种形态共用 */
}
.fw-inline .fw-head {
  height: 32px;
  padding: 0 10px;
  border-bottom: 1px solid var(--c-border-subtle);
}
.fw-inline .fw-title {
  font-size: var(--fs-13);
}
.fw-inline .fw-sub {
  max-width: 140px;
}
.fw-inline .fw-body {
  padding: 10px;
  min-width: 0;
  flex: 1 1 auto;
  min-height: 0;
  overflow-x: hidden;
  overflow-y: auto;
}

/* 内嵌下所有块都限制在面板宽度内，谁也不许按内容撑开 */
.fw-inline .fw-form,
.fw-inline .fw-list,
.fw-inline .fw-saved,
.fw-inline .fw-actions,
.fw-inline .fw-field,
.fw-inline .fw-input {
  min-width: 0;
  width: 100%;
  box-sizing: border-box;
}

/* 地址 + 端口：窄的时候一个字段一行（端口也全宽），宽了才并排。
   基础样式就写成单列 —— 断点失效最多是多占一行，不会顶出面板。 */
.fw-inline .fw-fields {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  width: 100%;
  min-width: 0;
}
.fw-inline .fw-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  width: 100%;
}
.fw-inline .fw-field.port {
  flex: none;
}

@container fw (min-width: 360px) {
  .fw-inline .fw-row {
    grid-template-columns: minmax(0, 1fr) 96px;
  }
}

/* 面板拉宽到 560 以上：绑定和目标并成两列，省得 IP 输入框被拉成一条长带子。
   auto-fit 让「动态 -D」只有一行字段时仍然独占整行，不会空出半列。 */
@container fw (min-width: 560px) {
  .fw-inline .fw-fields {
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
  }
}

/* 再窄一点（约 280px 的默认面板）：端口框不必占满整行，跟着左边对齐就行 */
@container fw (max-width: 359px) {
  /* 窄面板里 banner 挤着标题，收掉它，标题本身已经说明是哪条连接 */
  .fw-inline .fw-sub {
    display: none;
  }
  .fw-inline .fw-field.port {
    width: 100%;
    max-width: 120px;
  }
  .fw-inline .fw-actions .fw-btn.primary {
    width: 100%;
    justify-content: center;
  }
}

/* 窄窗里的浮窗：窗口窄于约 570px 时卡片被 max-width 压到 100%，而动作条
   原先不换行 —— 三颗按钮加「持久化」勾选会顶出卡片右边缘 */
@container fw (max-width: 420px) {
  .fw:not(.fw-inline) .fw-sub {
    display: none;
  }
  .fw:not(.fw-inline) .fw-actions {
    flex-wrap: wrap;
    row-gap: 6px;
  }
  .fw:not(.fw-inline) .fw-actions .fw-btn.primary {
    width: 100%;
    justify-content: center;
  }
}

/* 三段式：等分且允许收缩，窄到 260px 也不会溢出 */
.fw-inline .fw-seg {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.fw-inline .fw-seg button {
  min-width: 0;
  padding: 0 2px;
  font-size: var(--fs-11);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.fw-inline .fw-rule {
  min-width: 0;
}
.fw-inline .fw-list li {
  height: auto;
  min-height: 30px;
  padding: 4px 8px;
}

.fw-inline .fw-actions {
  flex-wrap: wrap;
  row-gap: 6px;
}
.fw-inline .fw-note {
  display: block;
}
/* socks5://127.0.0.1:1080 这种整串代码在 260px 里也要能断行 */
.fw-inline .fw-tip,
.fw-inline .fw-note {
  overflow-wrap: anywhere;
}

/* 浮窗形态下 `.fw` 就是卡片：ModalDialog 传了 `card: false`，只提供遮罩、
   Esc 与焦点圈定，卡片表皮由这里的 .modal-card / .modal-card-glass 叠加；
   内嵌形态则是工具面板里的一页，不吃遮罩也不套卡片。 */
.fw {
  width: 520px;
  /* 嵌入模式不走 modal-card，纵向排列与裁切得自己留着 */
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border-radius: var(--r-lg);
  /* 容器查询的基准：拖面板边界或窗口变窄时，字段排布按卡片实际宽度重排 */
  container-type: inline-size;
  container-name: fw;
}

/* 浮层版用带高光边的玻璃：背后是终端，需要一点分离感 */
.fw:not(.fw-inline) {
  background: var(--glass-specular), var(--glass-bg-elevated);
  box-shadow: var(--rim-inset), 0 0 0 1px var(--glass-rim),
    0 0 0 1.5px var(--c-inlay), var(--shadow-float);
}

.fw-head {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 44px;
  padding: 0 var(--pad-dialog-x);
  border-bottom: 1px solid var(--c-border-subtle);
  color: var(--c-text-secondary);
}
.fw-title {
  font-size: var(--fs-14);
  font-weight: 600;
  color: var(--c-text-primary);
}
.fw-sub {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  max-width: 240px;
}
.fw-x {
  flex: 0 0 auto;
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
}
.fw-x:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

.fw-body {
  padding: var(--pad-dialog-y) var(--pad-dialog-x);
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.fw-hint,
.fw-empty {
  margin: 0;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}

.fw-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 168px;
  overflow-y: auto;
}
.fw-list li {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 30px;
  padding: 0 8px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
}
.fw-kind {
  flex: 0 0 auto;
  font-size: var(--fs-11);
  padding: 1px 6px;
  border-radius: var(--r-xs);
  color: var(--c-text-secondary);
  background: var(--c-bg-surface);
  border: 1px solid var(--c-border-subtle);
}
.fw-kind.local {
  color: var(--c-accent);
  border-color: var(--c-accent-soft);
  background: var(--c-accent-soft);
}
.fw-kind.remote {
  color: var(--c-warning);
  border-color: color-mix(in srgb, var(--c-warning) 32%, transparent);
  background: color-mix(in srgb, var(--c-warning) 12%, transparent);
}

.fw-keep {
  flex: 0 0 auto;
  width: 22px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.fw-keep:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.fw-keep.on {
  color: var(--c-accent);
}

.fw-saved {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.fw-saved-head {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.fw-saved-n {
  min-width: 16px;
  height: 16px;
  padding: 0 4px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 999px;
  background: var(--c-bg-subtle);
  border: 1px solid var(--c-border-subtle);
  font-size: 10px;
  color: var(--c-text-secondary);
}
/* 收藏区头部那句说明：窄面板下换行，不跟计数挤成一行 */
.fw-saved-tip {
  min-width: 0;
  flex: 1 1 auto;
  font-size: 10px;
  color: var(--c-text-disabled);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.fw-inline .fw-saved-tip {
  display: none;
}
/* 收藏行的「连上开」开关：整行可点，命中区比 12px 的小方块宽 */
.fw-auto {
  flex: 0 0 auto;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: 10px;
  color: var(--c-text-tertiary);
  cursor: pointer;
  user-select: none;
}
.fw-auto input {
  width: 12px;
  height: 12px;
  accent-color: var(--c-accent);
}
@container fw (max-width: 359px) {
  .fw-auto span {
    display: none;
  }
}
.fw-persist {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  cursor: pointer;
  user-select: none;
}
.fw-persist input {
  width: 12px;
  height: 12px;
  accent-color: var(--c-accent);
}
.fw-rule {
  flex: 1 1 auto;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.fw-stop {
  flex: 0 0 auto;
  width: 22px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.fw-stop:hover:not(:disabled) {
  color: var(--c-danger);
  background: var(--c-bg-hover);
}

/* 规则行可点：点一下把四条参数抄回表单，比重新打一遍省事 */
.fw-item {
  cursor: pointer;
  transition:
    background var(--dur-fast) var(--ease),
    border-color var(--dur-fast) var(--ease);
}
.fw-item:hover {
  border-color: var(--c-border-strong);
  background: var(--c-bg-hover);
}

/* 停止失败：整行换成危险色底 + 红线，图标 title 说明原因；
   规则本身还活着，再点一次停止就是重试 */
.fw-list li.is-failed {
  border-color: color-mix(in srgb, var(--c-danger) 32%, transparent);
  background: var(--c-danger-soft);
}
.fw-fail {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  color: var(--c-danger);
}

.fw-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-top: 10px;
  border-top: 1px dashed var(--c-border-subtle);
}

.fw-seg {
  display: flex;
  gap: 2px;
  padding: 2px;
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
  border: 1px solid var(--c-border-subtle);
}
.fw-seg button {
  flex: 1 1 0;
  height: 24px;
  border-radius: var(--r-xs);
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
}
.fw-seg button.on {
  background: var(--c-bg-surface);
  color: var(--c-accent);
  box-shadow: var(--shadow-card);
}

.fw-row {
  display: flex;
  gap: var(--s-2);
}
.fw-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}
.fw-field.grow {
  flex: 1 1 auto;
}
.fw-field.port {
  flex: 0 0 96px;
}
.fw-label {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.fw-input {
  height: 30px;
  width: 100%;
  padding: 0 var(--s-2);
  border: 1px solid var(--c-border-strong);
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
  font-size: var(--fs-13);
  outline: none;
  transition: border-color var(--dur-fast), background var(--dur-fast);
}
.fw-input:focus {
  border-color: var(--c-accent);
  background: var(--c-bg-surface);
}

.fw-tip,
.fw-note {
  margin: 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  line-height: 1.6;
}
.fw-tip code {
  padding: 1px 4px;
  border-radius: var(--r-xs);
  background: var(--c-bg-subtle);
  border: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
}
.fw-err {
  margin: 0;
  font-size: var(--fs-12);
  color: var(--c-danger);
}

.fw-actions {
  display: flex;
  align-items: center;
  gap: var(--s-2);
}
.fw-btn {
  height: 28px;
  padding: 0 12px;
  display: flex;
  align-items: center;
  gap: 4px;
  border-radius: var(--r-sm);
  font-size: var(--fs-12);
  border: 1px solid var(--c-border-strong);
  color: var(--c-text-secondary);
  background: transparent;
}
.fw-btn.primary {
  background: var(--c-accent);
  border-color: var(--c-accent);
  color: #fff;
}
.fw-btn.primary:hover:not(:disabled) {
  background: var(--c-accent-hover);
}
.fw-btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.fw-spin {
  animation: fw-spin 0.9s linear infinite;
}
@keyframes fw-spin {
  to {
    transform: rotate(360deg);
  }
}
</style>
