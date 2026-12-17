<script setup lang="ts">
/**
 * 工具面板的「服务日志」页：把远端 `tail -F` / `journalctl -f` 的输出跟读在面板里。
 *
 * 和「日志」页的区别：那一页记的是本机事件（连了谁、传了什么），
 * 这一页连着远端，是真正的服务器日志，按行缓存、可过滤、可导出。
 */

import { computed, nextTick, onMounted, ref, watch } from "vue";
import {
  ArrowDownToLine,
  Download,
  Eraser,
  Pause,
  Play,
  Radio,
  Square,
  TriangleAlert,
  X,
} from "lucide-vue-next";

import { store, containers, refreshContainers } from "../../store";
import { isImeEnter } from "../../utils/keyboard";
import {
  PRESET_FILES,
  clearTail,
  exportTail,
  initLogTailEvents,
  resetTail,
  startTail,
  stopTail,
  tailState,
  visibleRows,
  type LogTailMode,
} from "../../stores/logtail";

const target = ref(tailState.target);
const mode = ref<LogTailMode>(tailState.mode);
const lines = ref(tailState.lines);
const body = ref<HTMLElement | null>(null);

const rows = computed(() => visibleRows());
const connected = computed(() => store.conn.status === "online" && !!store.conn.sessionId);

/** 正在跟读的是另一台主机：数据不混用，但也不打断，切回来还能接着看 */
const otherSession = computed(
  () => tailState.running && tailState.sessionId !== store.conn.sessionId
);

/** 容器模式下可点的名字：只列跑着的（`docker logs -f` 在停着的容器上会立刻结束） */
const runningContainers = computed(() =>
  (containers.value?.items ?? []).filter((c) => c.state === "running").map((c) => c.name)
);

// 切到「容器」模式时顺手拉一次列表，省得让人先去容器页点一遍刷新
watch(mode, (m) => {
  if (m === "container" && !containers.value && connected.value) void refreshContainers();
});

/** 断线（会话 id 清空）才清场：切标签不动正在跑的流 */
watch(
  () => store.conn.sessionId,
  (id) => {
    if (!id) {
      if (tailState.running) void stopTail();
      resetTail();
    }
  }
);

function scrollToEnd() {
  const el = body.value;
  if (!el) return;
  el.scrollTop = el.scrollHeight;
}

// 新行进来时只有在跟随状态才滚：用户往上翻看历史不该被拽回底部
watch(
  () => tailState.rows.length,
  () => {
    if (!tailState.follow) return;
    void nextTick(scrollToEnd);
  }
);

function onScroll() {
  const el = body.value;
  if (!el) return;
  // 距底 24px 内算"在看最新"，超过就认为用户在翻历史
  const atEnd = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  tailState.follow = atEnd;
}

function jumpEnd() {
  tailState.follow = true;
  scrollToEnd();
}

async function toggle() {
  if (tailState.running) {
    await stopTail();
    return;
  }
  await startTail(store.conn.sessionId, target.value, mode.value, Number(lines.value) || 200);
}

// 服务名 / 路径里可能有中文：组词回车交给输入法，不启动跟读
function onTargetEnter(e: KeyboardEvent) {
  if (isImeEnter(e)) return;
  void toggle();
}

function fillFrom(path: string) {
  target.value = path;
}

onMounted(() => {
  void initLogTailEvents();
  if (tailState.follow) void nextTick(scrollToEnd);
});
</script>

<template>
  <section class="svclog">
    <div class="svc-form">
      <div class="svc-seg">
        <button :class="{ on: mode === 'file' }" title="跟读文件（tail -F）" @click="mode = 'file'">
          文件
        </button>
        <button
          :class="{ on: mode === 'journal' }"
          title="跟读 systemd 服务（journalctl -f）"
          @click="mode = 'journal'"
        >
          服务
        </button>
        <button
          :class="{ on: mode === 'container' }"
          title="跟读容器日志（docker logs -f）"
          @click="mode = 'container'"
        >
          容器
        </button>
      </div>

      <input
        v-model="target"
        class="svc-input mono"
        :list="mode === 'file' ? 'svc-presets' : undefined"
        :placeholder="
          mode === 'file'
            ? '/var/log/nginx/error.log'
            : mode === 'journal'
              ? 'nginx.service / sshd'
              : '容器名，如 nginx'
        "
        spellcheck="false"
        @keydown.enter="onTargetEnter"
      />
      <datalist id="svc-presets">
        <option v-for="p in PRESET_FILES" :key="p" :value="p" />
      </datalist>

      <input
        v-model.number="lines"
        class="svc-lines tabular"
        type="number"
        min="10"
        max="5000"
        step="10"
        title="首次拉取的行数"
      />

      <button
        class="svc-run"
        :class="{ stop: tailState.running }"
        :disabled="tailState.loading || (!connected && !tailState.running)"
        :title="tailState.running ? '停止跟读' : '开始跟读'"
        @click="toggle"
      >
        <Square v-if="tailState.running" :size="13" :stroke-width="1.5" />
        <Play v-else :size="13" :stroke-width="1.5" />
        <span>{{ tailState.running ? "停止" : "跟读" }}</span>
      </button>
    </div>

    <div v-if="mode === 'file'" class="svc-presets">
      <button
        v-for="p in PRESET_FILES.slice(0, 4)"
        :key="p"
        class="svc-chip mono"
        :title="p"
        @click="fillFrom(p)"
      >
        {{ p.replace("/var/log/", "") }}
      </button>
    </div>

    <!-- 容器模式：直接列出跑着的容器，省得手打名字（打错一个字符就是空面板） -->
    <div v-else-if="mode === 'container'" class="svc-presets">
      <button
        v-for="c in runningContainers.slice(0, 5)"
        :key="c"
        class="svc-chip mono"
        :title="`跟读 ${c} 的日志`"
        @click="fillFrom(c)"
      >
        {{ c }}
      </button>
      <span v-if="!runningContainers.length" class="svc-chip-none">
        {{
          containers?.available === false
            ? "这台机器上 docker 不可用"
            : "还没读到容器，点上方「跟读」前先在容器页刷新一次"
        }}
      </span>
    </div>

    <div class="svc-bar">
      <span class="svc-state" :class="{ live: tailState.running && !otherSession }">
        <Radio :size="11" :stroke-width="1.8" />
        {{
          otherSession
            ? `另一台主机的 ${tailState.target}`
            : tailState.running
              ? "跟读中"
              : tailState.exit || "未开始"
        }}
      </span>
      <span class="svc-count tabular">{{ rows.length }} / {{ tailState.rows.length }}</span>
      <input v-model="tailState.filter" class="svc-filter" placeholder="过滤" spellcheck="false" />
      <button
        class="svc-ico"
        :title="tailState.follow ? '暂停滚动（内容继续接收）' : '跳到最新'"
        @click="tailState.follow ? (tailState.follow = false) : jumpEnd()"
      >
        <Pause v-if="tailState.follow" :size="12" :stroke-width="1.5" />
        <ArrowDownToLine v-else :size="12" :stroke-width="1.5" />
      </button>
      <button class="svc-ico" title="导出为 txt" :disabled="!rows.length" @click="exportTail">
        <Download :size="12" :stroke-width="1.5" />
      </button>
      <button
        class="svc-ico"
        title="清空缓冲"
        :disabled="!tailState.rows.length"
        @click="clearTail"
      >
        <Eraser :size="12" :stroke-width="1.5" />
      </button>
    </div>

    <p v-if="tailState.error" class="svc-err">
      <TriangleAlert :size="12" :stroke-width="1.6" />
      <span>{{ tailState.error }}</span>
      <button class="svc-x" title="关掉" @click="tailState.error = ''">
        <X :size="11" :stroke-width="1.8" />
      </button>
    </p>

    <div ref="body" class="svc-body mono" @scroll="onScroll">
      <p v-if="!tailState.rows.length" class="svc-empty">
        {{
          connected
            ? "填一个日志路径、systemd 单元或容器名，点「跟读」。"
            : "先连一台主机，再回来跟读它的日志。"
        }}
      </p>
      <p v-else-if="!rows.length" class="svc-empty">没有匹配「{{ tailState.filter }}」的行。</p>
      <template v-else>
        <div v-for="r in rows" :key="r.i" class="svc-line">
          <span class="svc-no tabular">{{ r.i + 1 }}</span>
          <span class="svc-text">{{ r.text }}</span>
        </div>
      </template>
    </div>

    <button v-if="!tailState.follow && tailState.rows.length" class="svc-jump" @click="jumpEnd">
      跳到最新
    </button>
  </section>
</template>

<style scoped>
.svclog {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
}

.svc-form {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 0 0 auto;
  padding: 8px 10px 6px;
}

.svc-seg {
  display: inline-flex;
  flex: 0 0 auto;
  padding: 2px;
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
}
.svc-seg button {
  height: 20px;
  padding: 0 7px;
  border-radius: var(--r-xs);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.svc-seg button.on {
  background: var(--c-bg-surface);
  color: var(--c-text-primary);
  box-shadow: var(--shadow-card);
}

.svc-input {
  flex: 1 1 auto;
  min-width: 0;
  height: 24px;
  padding: 0 8px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-sm);
  background: var(--c-bg-surface);
  font-size: var(--fs-11);
}
.svc-input:focus {
  border-color: var(--c-accent);
}

.svc-lines {
  flex: 0 0 auto;
  width: 54px;
  height: 24px;
  padding: 0 4px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-sm);
  background: var(--c-bg-surface);
  font-size: var(--fs-11);
  text-align: center;
}

.svc-run {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex: 0 0 auto;
  height: 24px;
  padding: 0 9px;
  border-radius: var(--r-sm);
  background: var(--c-accent);
  color: #fff;
  font-size: var(--fs-11);
}
.svc-run:disabled {
  opacity: 0.45;
}
.svc-run.stop {
  background: var(--c-danger, #cf222e);
}

.svc-presets {
  display: flex;
  gap: 4px;
  flex: 0 0 auto;
  padding: 0 10px 6px;
  overflow: hidden;
}
.svc-chip {
  height: 18px;
  padding: 0 6px;
  border-radius: var(--r-xs);
  background: var(--c-bg-subtle);
  color: var(--c-text-tertiary);
  font-size: 10px;
  white-space: nowrap;
}
.svc-chip:hover {
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
/* 容器模式下列表还没读到时占这一行，不塌成空白 */
.svc-chip-none {
  align-self: center;
  font-size: 10px;
  color: var(--c-text-tertiary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.svc-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 0 0 auto;
  height: 28px;
  padding: 0 10px;
  border-top: 1px solid var(--c-border-subtle);
  border-bottom: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}

.svc-state {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  flex: 0 0 auto;
  max-width: 45%;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.svc-state.live {
  color: var(--c-success, #1a7f37);
}

.svc-count {
  flex: 0 0 auto;
  font-size: 10px;
}

.svc-filter {
  flex: 1 1 auto;
  min-width: 0;
  height: 20px;
  padding: 0 7px;
  border-radius: var(--r-xs);
  background: var(--c-bg-subtle);
  font-size: var(--fs-11);
}

.svc-ico {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 20px;
  height: 20px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.svc-ico:hover:not(:disabled) {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.svc-ico:disabled {
  opacity: 0.4;
}

.svc-err {
  display: flex;
  align-items: center;
  gap: 5px;
  margin: 0;
  padding: 5px 10px;
  background: var(--c-danger-soft, #fdeced);
  color: var(--c-danger, #cf222e);
  font-size: var(--fs-11);
}
.svc-x {
  margin-left: auto;
  display: flex;
  color: inherit;
  opacity: 0.7;
}

.svc-body {
  flex: 1 1 auto;
  min-height: 0;
  overflow: auto;
  padding: 4px 0 8px;
  font-size: 11.5px;
  line-height: 1.55;
  background: var(--c-bg-surface);
}

.svc-line {
  display: flex;
  gap: 8px;
  padding: 0 10px;
}
.svc-line:hover {
  background: var(--c-bg-hover);
}
.svc-no {
  flex: 0 0 auto;
  width: 30px;
  text-align: right;
  color: var(--c-text-disabled, #b8c2d0);
  font-size: 10px;
  user-select: none;
}
.svc-text {
  flex: 1;
  min-width: 0;
  white-space: pre-wrap;
  word-break: break-word;
  color: var(--c-text-primary);
}

.svc-empty {
  padding: 20px 16px;
  color: var(--c-text-tertiary);
  font-size: var(--fs-12);
  text-align: center;
  line-height: 1.6;
}

/* 用户往上翻时给个回底部的入口，不用一路滚 */
.svc-jump {
  position: absolute;
  right: 12px;
  bottom: 12px;
  height: 22px;
  padding: 0 10px;
  border-radius: 11px;
  background: var(--c-accent);
  color: #fff;
  font-size: var(--fs-11);
  box-shadow: 0 2px 8px rgba(47, 107, 255, 0.3);
}

/* 窄面板：路径输入独占一行，预设与工具栏不换行挤压 */
@container toolpanel (max-width: 460px) {
  .svc-form {
    flex-wrap: wrap;
  }
  .svc-input {
    order: 3;
    flex: 1 0 100%;
  }
  .svc-presets {
    display: none;
  }
}
</style>
