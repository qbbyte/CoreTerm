<script setup lang="ts">
/**
 * 多机批量执行：勾一组主机，跑同一条命令，把每台的输出排在一起看。
 *
 * 与「命令广播」的区别：广播是把键盘输入同时打给**已经连着**的那几个终端，
 * 看得见的是各自的终端窗口；这里是"发出去、等回来、对齐着比"，不需要先开标签，
 * 结果集中成一列，适合"看看这批机器的磁盘还剩多少"这类巡检。
 *
 * 并发在 store 里按 4 台起步，一次全量开满容易被目标机当成爆破。
 */

import { computed, ref } from "vue";
import {
  CheckCheck,
  ChevronDown,
  Copy,
  LoaderCircle,
  Play,
  Search,
  Server,
  Square,
  X,
} from "lucide-vue-next";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { runBatch, stopBatch, store } from "../store";
import { splitGroup, UNGROUPED } from "../utils/groups";
import type { BatchResult } from "../types";

const q = ref("");
const filter = ref("*");
const err = ref("");
const copied = ref("");

/** 批量执行只按顶层分组筛：几十个二级目录在这里摆一排 chips 反而碍事 */
const groupKey = (group: string | undefined) => splitGroup(group ?? "")[0] || UNGROUPED;

const rows = computed(() => {
  const kw = q.value.trim().toLowerCase();
  return store.sessions.filter((s) => {
    if (filter.value !== "*" && groupKey(s.group) !== filter.value) return false;
    if (!kw) return true;
    return (
      s.name.toLowerCase().includes(kw) ||
      s.host.toLowerCase().includes(kw) ||
      s.user.toLowerCase().includes(kw)
    );
  });
});

const chips = computed(() => {
  const count = new Map<string, number>();
  for (const s of store.sessions) {
    const g = groupKey(s.group);
    count.set(g, (count.get(g) ?? 0) + 1);
  }
  return [...count.entries()].map(([name, n]) => ({ name, n }));
});

const selected = computed(() => store.batch.selected);
const allVisibleSelected = computed(
  () => rows.value.length > 0 && rows.value.every((s) => selected.value.includes(s.id))
);

const done = computed(() => {
  const list = store.batch.results;
  return {
    ok: list.filter((r) => r.status === "ok").length,
    fail: list.filter((r) => r.status === "fail").length,
    total: list.length,
  };
});

function isOn(id: string) {
  return selected.value.includes(id);
}

function toggle(id: string) {
  store.batch.selected = isOn(id)
    ? selected.value.filter((x) => x !== id)
    : [...selected.value, id];
}

function toggleAllVisible() {
  if (allVisibleSelected.value) {
    const visible = new Set(rows.value.map((s) => s.id));
    store.batch.selected = selected.value.filter((id) => !visible.has(id));
    return;
  }
  const merged = new Set(selected.value);
  for (const s of rows.value) merged.add(s.id);
  store.batch.selected = [...merged];
}

function clearSelection() {
  store.batch.selected = [];
}

async function run() {
  if (store.batch.running) return;
  err.value = "";
  try {
    await runBatch();
  } catch (e) {
    err.value = e instanceof Error ? e.message : String(e);
  }
}

function statusText(r: BatchResult) {
  if (r.status === "queued") return r.error ? "未执行" : "等待";
  if (r.status === "running") return "执行中";
  if (r.status === "ok") return r.exitCode > 0 ? `退出码 ${r.exitCode}` : "成功";
  return "失败";
}

async function copyResult(r: BatchResult) {
  const body = [
    `# ${r.name} ${r.host}`,
    r.stdout.trim(),
    r.stderr.trim() ? `\n[stderr]\n${r.stderr.trim()}` : "",
    r.error ? `\n[error]\n${r.error}` : "",
  ]
    .filter(Boolean)
    .join("\n");
  try {
    await writeText(body);
    copied.value = r.key;
    window.setTimeout(() => {
      if (copied.value === r.key) copied.value = "";
    }, 1200);
  } catch {
    // 剪贴板被占用时忽略，别为了一次复制打断整个巡检
  }
}

function clearResults() {
  store.batch.results = [];
  store.batch.command = "";
}
</script>

<template>
  <div class="bb">
    <!-- 左：选主机 -->
    <aside class="pick">
      <div class="pick-head">
        <label class="search-wrap">
          <Search :size="13" :stroke-width="1.5" class="search-icon" />
          <input v-model="q" class="search" placeholder="搜索主机" spellcheck="false" />
        </label>
        <button
          class="mini"
          :title="allVisibleSelected ? '取消选中当前列表' : '选中当前列表全部'"
          @click="toggleAllVisible"
        >
          <CheckCheck :size="13" :stroke-width="1.5" />
        </button>
      </div>

      <div v-if="chips.length > 1" class="chips">
        <button class="chip" :class="{ on: filter === '*' }" @click="filter = '*'">
          全部 <span class="n">{{ store.sessions.length }}</span>
        </button>
        <button
          v-for="c in chips"
          :key="c.name"
          class="chip"
          :class="{ on: filter === c.name }"
          @click="filter = filter === c.name ? '*' : c.name"
        >
          {{ c.name }} <span class="n">{{ c.n }}</span>
        </button>
      </div>

      <div class="list scroll-y">
        <label v-for="s in rows" :key="s.id" class="row" :class="{ on: isOn(s.id) }">
          <input type="checkbox" :checked="isOn(s.id)" @change="toggle(s.id)" />
          <span class="ava">
            <Server :size="13" :stroke-width="1.5" />
          </span>
          <span class="cell">
            <b class="ellipsis">{{ s.name }}</b>
            <span class="sub ellipsis">{{ s.user }}@{{ s.host }}</span>
          </span>
          <span v-if="s.group" class="pill" :title="s.group">{{ s.group }}</span>
        </label>
        <p v-if="!rows.length" class="empty">没有匹配的主机。</p>
      </div>

      <div class="pick-foot">
        <span
          >已选 <b class="tabular">{{ selected.length }}</b> 台</span
        >
        <button v-if="selected.length" class="link" @click="clearSelection">清空</button>
      </div>
    </aside>

    <!-- 右：命令 + 结果 -->
    <section class="run">
      <div class="cmd">
        <textarea
          v-model="store.batch.command"
          class="cmd-input mono"
          rows="3"
          placeholder="uptime; df -h /"
          spellcheck="false"
          :disabled="store.batch.running"
          @keydown.ctrl.enter.prevent="run"
        ></textarea>
        <div class="cmd-actions">
          <button
            class="btn-fill"
            :disabled="store.batch.running || !selected.length || !store.batch.command.trim()"
            @click="run"
          >
            <Play :size="13" :stroke-width="1.5" />
            执行
          </button>
          <button v-if="store.batch.running" class="btn-line" @click="stopBatch()">
            <Square :size="12" :stroke-width="1.5" />
            停止
          </button>
          <span class="grow"></span>
          <label class="opt">
            <span>并发</span>
            <input
              v-model.number="store.batch.concurrency"
              type="number"
              min="1"
              max="16"
              class="num tabular"
              :disabled="store.batch.running"
            />
          </label>
          <label class="opt">
            <span>超时</span>
            <input
              v-model.number="store.batch.timeout"
              type="number"
              min="5"
              max="600"
              class="num tabular"
              :disabled="store.batch.running"
            />
            <span>秒</span>
          </label>
        </div>
        <p class="hint">
          每台独立建一条连接，跑完即断；主机指纹仍按 known_hosts
          校验，未确认过的机器请先在终端里连一次。
          <span class="kbd-hint"> <kbd>Ctrl</kbd> + <kbd>Enter</kbd> 执行 </span>
        </p>
        <p v-if="err" class="err">{{ err }}</p>
      </div>

      <div class="results-head">
        <span class="r-title">结果</span>
        <span v-if="done.total" class="r-sum">
          <b class="ok">{{ done.ok }}</b> 成功 · <b class="bad">{{ done.fail }}</b> 失败 · 共
          {{ done.total }}
        </span>
        <span class="grow"></span>
        <button v-if="done.total && !store.batch.running" class="link" @click="clearResults">
          <X :size="12" :stroke-width="1.5" />
          清空结果
        </button>
      </div>

      <ul v-if="store.batch.results.length" class="results scroll-y">
        <li v-for="r in store.batch.results" :key="r.key" class="res" :class="r.status">
          <div class="res-head">
            <span
              class="dot"
              :class="
                r.status === 'ok'
                  ? 'dot-online'
                  : r.status === 'fail'
                    ? 'dot-error'
                    : r.status === 'running'
                      ? 'dot-connecting'
                      : 'dot-offline'
              "
            ></span>
            <b class="res-name ellipsis">{{ r.name }}</b>
            <span class="res-host mono ellipsis">{{ r.host }}</span>
            <span class="grow"></span>
            <LoaderCircle
              v-if="r.status === 'running'"
              :size="12"
              :stroke-width="1.5"
              class="spin"
            />
            <span class="res-state">{{ statusText(r) }}</span>
            <span v-if="r.durationMs" class="res-time tabular">
              {{ (r.durationMs / 1000).toFixed(1) }}s
            </span>
            <button
              v-if="r.stdout || r.stderr || r.error"
              class="mini"
              :title="copied === r.key ? '已复制' : '复制这台的结果'"
              @click="copyResult(r)"
            >
              <Copy :size="11" :stroke-width="1.5" />
            </button>
          </div>
          <details v-if="r.stdout.trim()" class="out-wrap" open>
            <summary>标准输出</summary>
            <pre class="out mono">{{ r.stdout.trim() }}</pre>
          </details>
          <details v-if="r.stderr.trim()" class="out-wrap" open>
            <summary class="warn">错误输出</summary>
            <pre class="out mono warn">{{ r.stderr.trim() }}</pre>
          </details>
          <p v-if="r.error" class="err-line">{{ r.error }}</p>
        </li>
      </ul>

      <div v-else class="results-empty">
        <ChevronDown :size="14" :stroke-width="1.5" />
        <p>选好主机、写好命令，点「执行」。</p>
        <p class="sub">同一个本地端口想同时连多台做转发是行不通的，转发请到右栏「转发」页。</p>
      </div>
    </section>
  </div>
</template>

<style scoped>
.bb {
  display: flex;
  height: 100%;
  min-height: 0;
  background: var(--c-bg-surface);
}

/* ---------------------------------------------------------------- 左侧选择 */
.pick {
  display: flex;
  flex-direction: column;
  flex: 0 0 296px;
  min-width: 0;
  min-height: 0;
  border-right: 1px solid var(--c-border-subtle);
}
.pick-head {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 0 0 auto;
  padding: 10px var(--pad-panel-x) 0;
}
.search-wrap {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 1 1 auto;
  min-width: 0;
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

.chips {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: 0 0 auto;
  padding: 8px var(--pad-panel-x) 0;
  overflow-x: auto;
  scrollbar-width: none;
}
.chips::-webkit-scrollbar {
  display: none;
}
.chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex: 0 0 auto;
  height: 22px;
  padding: 0 8px;
  border: 1px solid var(--c-border-subtle);
  border-radius: 999px;
  background: var(--c-bg-subtle);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.chip.on {
  border-color: var(--c-accent);
  background: var(--c-accent-soft);
  color: var(--c-accent);
}
.n {
  opacity: 0.7;
  font-variant-numeric: tabular-nums;
}

.list {
  flex: 1 1 auto;
  min-height: 0;
  padding: 6px 0;
}
.row {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 38px;
  padding: 0 var(--pad-panel-x);
  cursor: pointer;
  user-select: none;
}
.row:hover {
  background: var(--c-bg-hover);
}
.row.on {
  background: var(--c-accent-soft);
}
.row input {
  flex: 0 0 auto;
  width: 13px;
  height: 13px;
  accent-color: var(--c-accent);
}
.ava {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 22px;
  height: 22px;
  border-radius: var(--r-xs);
  background: var(--c-bg-subtle);
  color: var(--c-text-tertiary);
}
.cell {
  display: flex;
  flex-direction: column;
  gap: 1px;
  flex: 1 1 auto;
  min-width: 0;
}
.cell b {
  font-size: var(--fs-12);
  font-weight: 500;
  color: var(--c-text-primary);
}
.sub {
  font-size: 10px;
  color: var(--c-text-tertiary);
}
.pill {
  flex: 0 0 auto;
  max-width: 64px;
  padding: 1px 5px;
  border-radius: 999px;
  background: var(--c-bg-subtle);
  border: 1px solid var(--c-border-subtle);
  font-size: 10px;
  color: var(--c-text-tertiary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.empty {
  margin: 0;
  padding: 24px var(--s-3);
  text-align: center;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}

.pick-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex: 0 0 auto;
  height: 34px;
  padding: 0 var(--pad-panel-x);
  border-top: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.link {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: var(--fs-11);
  color: var(--c-accent);
}

/* ---------------------------------------------------------------- 右侧执行区 */
.run {
  display: flex;
  flex-direction: column;
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
}
.cmd {
  display: flex;
  flex-direction: column;
  gap: 8px;
  flex: 0 0 auto;
  padding: 12px var(--pad-panel-x);
  border-bottom: 1px solid var(--c-border-subtle);
}
.cmd-input {
  width: 100%;
  min-height: 62px;
  max-height: 180px;
  padding: 8px var(--s-2);
  border: 1px solid var(--c-border-strong);
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
  font-size: var(--fs-13);
  line-height: 1.55;
  color: var(--c-text-primary);
  resize: vertical;
  outline: none;
}
.cmd-input:focus {
  border-color: var(--c-accent);
  background: var(--c-bg-surface);
}
.cmd-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.btn-fill,
.btn-line {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 12px;
  border-radius: var(--r-sm);
  font-size: var(--fs-12);
}
.btn-fill {
  background: var(--c-accent);
  color: var(--c-on-accent);
}
.btn-fill:hover:not(:disabled) {
  background: var(--c-accent-hover);
}
.btn-fill:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}
.btn-line {
  border: 1px solid var(--c-border-strong);
  color: var(--c-text-secondary);
}
.btn-line:hover {
  border-color: var(--c-danger);
  color: var(--c-danger);
}

.opt {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.num {
  width: 52px;
  height: 26px;
  padding: 0 6px;
  border: 1px solid var(--c-border-strong);
  border-radius: var(--r-sm);
  background: var(--c-bg-subtle);
  font-size: var(--fs-12);
  color: var(--c-text-primary);
  outline: none;
}
.num:focus {
  border-color: var(--c-accent);
}

.hint {
  margin: 0;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  font-size: 11px;
  line-height: 1.6;
  color: var(--c-text-tertiary);
}
.kbd-hint {
  color: var(--c-text-disabled);
  white-space: nowrap;
}
kbd {
  padding: 0 4px;
  border-radius: 3px;
  border: 1px solid var(--c-border-subtle);
  background: var(--c-bg-subtle);
  font-family: inherit;
  font-size: 10px;
}
.err {
  margin: 0;
  font-size: var(--fs-12);
  color: var(--c-danger);
}

.results-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 0 0 auto;
  height: 32px;
  padding: 0 var(--pad-panel-x);
  border-bottom: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.r-title {
  font-size: var(--fs-12);
  font-weight: 600;
  color: var(--c-text-primary);
}
.r-sum {
  font-variant-numeric: tabular-nums;
}
.r-sum .ok {
  color: var(--c-success, #1a7f37);
}
.r-sum .bad {
  color: var(--c-danger);
}

.results {
  flex: 1 1 auto;
  min-height: 0;
  list-style: none;
  margin: 0;
  padding: 8px var(--pad-panel-x) 16px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.res {
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-md);
  background: var(--c-bg-subtle);
  overflow: hidden;
}
.res.ok {
  border-color: color-mix(in srgb, var(--c-success) 32%, transparent);
}
.res.fail {
  border-color: color-mix(in srgb, var(--c-danger) 32%, transparent);
}
.res-head {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 34px;
  padding: 0 10px;
  background: var(--c-bg-surface);
}
.res-name {
  font-size: var(--fs-12);
  font-weight: 500;
  color: var(--c-text-primary);
  max-width: 40%;
}
.res-host {
  font-size: 10px;
  color: var(--c-text-tertiary);
  max-width: 40%;
}
.res-state {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
  white-space: nowrap;
}
.res.fail .res-state {
  color: var(--c-danger);
}
.res-time {
  font-size: 10px;
  color: var(--c-text-tertiary);
}
.dot {
  flex: 0 0 auto;
  width: 6px;
  height: 6px;
  border-radius: 50%;
}

.out-wrap {
  border-top: 1px solid var(--c-border-subtle);
}
.out-wrap summary {
  padding: 4px 10px;
  font-size: 10px;
  color: var(--c-text-tertiary);
  cursor: pointer;
  user-select: none;
}
.out-wrap summary.warn {
  color: var(--c-danger);
}
.out {
  margin: 0;
  max-height: 220px;
  overflow: auto;
  padding: 8px 10px 10px;
  font-size: 11px;
  line-height: 1.6;
  color: var(--c-text-primary);
  white-space: pre-wrap;
  word-break: break-word;
  background: var(--c-bg-surface);
}
.out.warn {
  color: var(--c-danger);
}
.err-line {
  margin: 0;
  padding: 8px 10px;
  border-top: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
  color: var(--c-danger);
  background: var(--c-bg-surface);
}

.results-empty {
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  color: var(--c-text-tertiary);
  font-size: var(--fs-12);
}
.results-empty p {
  margin: 0;
}
.results-empty .sub {
  font-size: 11px;
  color: var(--c-text-disabled);
}

.mini {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 22px;
  height: 22px;
  border-radius: var(--r-xs);
  border: 1px solid var(--c-border-subtle);
  background: var(--c-bg-surface);
  color: var(--c-text-tertiary);
}
.mini:hover {
  color: var(--c-accent);
  border-color: var(--c-accent);
}
.pick-head .mini {
  width: 28px;
  height: 28px;
}

.spin {
  animation: bbspin 0.9s linear infinite;
}
@keyframes bbspin {
  to {
    transform: rotate(360deg);
  }
}

/* 窄窗：主机列表收到上面，结果在下，两栏改上下堆叠 */
@media (max-width: 980px) {
  .bb {
    flex-direction: column;
  }
  .pick {
    flex: 0 0 auto;
    max-height: 42%;
    border-right: 0;
    border-bottom: 1px solid var(--c-border-subtle);
  }
}
</style>
