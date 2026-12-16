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
    err.value = isRemote.value ? "远端端口要填 1–65535 的整数" : "本地端口要填 1–65535 的整数";
    return;
  }
  if (kind.value !== "dynamic" && (!destHost.value.trim() || !destPort.value)) {
    err.value = isRemote.value ? "本机目标与端口都要填" : "目标主机与目标端口都要填";
    return;
  }
  if (kind.value !== "dynamic" && !portOk(destPort.value)) {
    err.value = isRemote.value ? "本机端口要填 1–65535 的整数" : "目标端口要填 1–65535 的整数";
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
            <span class="fw-kind" :class="f.kind">{{ forwardKindLabel(f.kind) }}</span>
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
        <p v-else-if="connected" class="fw-empty">还没有转发规则，填下面的表单开一条。</p>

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
            <button :class="{ on: kind === 'local' }" @click="kind = 'local'">本地 -L</button>
            <button :class="{ on: kind === 'dynamic' }" @click="kind = 'dynamic'">动态 -D</button>
            <button :class="{ on: kind === 'remote' }" @click="kind = 'remote'">远程 -R</button>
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
              <LoaderCircle v-if="busy" :size="12" :stroke-width="1.5" class="fw-spin" />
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

<style scoped src="./forwardDialog.css"></style>
