<script setup lang="ts">
import { ref, computed } from "vue";
import { ArrowUp, ArrowDown, X, Inbox, Pause, Play, RotateCw } from "lucide-vue-next";
import {
  store,
  fmtSize,
  fmtSpeed,
  cancelTransfer,
  clearFinished,
  canRetryTransfer,
  pauseTransfer,
  resumePausedTransfer,
  resumeAllTransfers,
  retryTransfer,
  transferBlockedReason,
} from "../store";
import { labelOf, pctOf } from "../utils/transfer";

/** 由 DrawerShell 托管时隐藏标题行，标题与页签已经在壳上 */
defineProps<{ embedded?: boolean }>();

const filter = ref<"all" | "running" | "done">("all");

const list = computed(() => {
  if (filter.value === "all") return store.transfers;
  if (filter.value === "running") {
    // 「未完成」：运行中、已暂停，以及上次退出留下 / 失败待重试的任务
    return store.transfers.filter(
      (t) =>
        t.status === "running" ||
        t.status === "paused" ||
        t.status === "cancelled" ||
        t.status === "interrupted" ||
        t.status === "failed"
    );
  }
  return store.transfers.filter((t) => t.status === "done");
});

/** 正在占用带宽的任务数（暂停与已中断不计） */
const runningCount = computed(() => store.transfers.filter((t) => t.status === "running").length);
const cancelableCount = computed(
  () => store.transfers.filter((t) => t.status === "running" || t.status === "paused").length
);
const resumableCount = computed(
  () => store.transfers.filter((t) => canRetryTransfer(t.id) && !transferBlockedReason(t.id)).length
);

function cancelAll() {
  store.transfers
    .filter((t) => t.status === "running" || t.status === "paused")
    .forEach((t) => cancelTransfer(t.id));
}

/** 重试 / 继续按钮的提示：原会话未连接时说明原因并禁用 */
function retryTitle(id: string): string {
  const reason = transferBlockedReason(id);
  if (reason) return reason;
  const t = store.transfers.find((x) => x.id === id);
  return t?.status === "interrupted"
    ? "继续传输（已完成的文件会跳过）"
    : t?.status === "cancelled"
      ? "重新传输（已完成的文件会跳过）"
      : "重新传输（单文件从断点续传，目录跳过已完成文件）";
}
</script>

<template>
  <section class="panel">
    <div class="panel-toolbar">
      <template v-if="!embedded">
        <span class="panel-title">传输队列</span>
        <span v-if="runningCount" class="badge tabular">{{ runningCount }}</span>
      </template>
      <div class="segs" :class="{ 'segs-flush': embedded }">
        <button class="seg" :class="{ 'seg-on': filter === 'all' }" @click="filter = 'all'">
          全部
        </button>
        <button class="seg" :class="{ 'seg-on': filter === 'running' }" @click="filter = 'running'">
          未完成
        </button>
        <button class="seg" :class="{ 'seg-on': filter === 'done' }" @click="filter = 'done'">
          已完成
        </button>
      </div>
      <span class="grow"></span>
      <button class="link" :disabled="!resumableCount" @click="resumeAllTransfers">全部继续</button>
      <button class="link" :disabled="!cancelableCount" @click="cancelAll">全部取消</button>
      <button class="link" :disabled="!store.transfers.length" @click="clearFinished">
        清空已完成
      </button>
    </div>

    <div class="scroll-y rows">
      <template v-if="list.length">
        <div v-for="t in list" :key="t.id" class="task">
          <span class="dir" :class="t.dir === 'up' ? 'dir-up' : 'dir-down'">
            <component :is="t.dir === 'up' ? ArrowUp : ArrowDown" :size="12" :stroke-width="1.5" />
          </span>
          <span class="tname">
            <span class="tname-t ellipsis">{{ t.name }}</span>
            <!-- 整目录才显示文件计数，单文件多一个「1/1」反而碍眼 -->
            <span v-if="t.files > 1" class="tcount tabular">
              {{ Math.min(t.doneFiles, t.files) }}/{{ t.files }}
            </span>
          </span>
          <span
            class="tpath ellipsis tabular"
            :title="t.sessionName ? `${t.sessionName} · ${t.target}` : t.target"
            >{{ t.target }}</span
          >
          <span class="tstate">
            <span v-if="t.status === 'done'" class="tag tag-success">完成</span>
            <span v-else-if="t.status === 'failed'" class="tag tag-danger" :title="t.error"
              >失败</span
            >
            <span v-else-if="t.status === 'cancelled'" class="tag tag-muted">已取消</span>
            <span
              v-else-if="t.status === 'interrupted'"
              class="tag tag-warn"
              :title="t.error || '上次退出时未完成，连接原会话后可继续'"
              >已中断</span
            >
            <span v-else class="tsize tabular"
              >{{ fmtSize(t.transferred) }} / {{ fmtSize(t.size) }}</span
            >
          </span>
          <span class="tspeed tabular">
            {{ t.status === "running" ? fmtSpeed(t.speed) : labelOf(t.status) }}
          </span>
          <span class="tact">
            <button
              v-if="t.status === 'running'"
              class="mini"
              title="暂停"
              @click="pauseTransfer(t.id)"
            >
              <Pause :size="11" :stroke-width="1.5" />
            </button>
            <button
              v-else-if="t.status === 'paused'"
              class="mini"
              title="继续"
              @click="resumePausedTransfer(t.id)"
            >
              <Play :size="11" :stroke-width="1.5" />
            </button>
            <button
              v-if="t.status === 'running' || t.status === 'paused'"
              class="mini"
              title="取消"
              @click="cancelTransfer(t.id)"
            >
              <X :size="11" :stroke-width="1.5" />
            </button>
            <button
              v-else-if="canRetryTransfer(t.id)"
              class="mini mini-retry"
              :title="retryTitle(t.id)"
              :disabled="!!transferBlockedReason(t.id)"
              @click="retryTransfer(t.id)"
            >
              <component
                :is="t.status === 'interrupted' ? Play : RotateCw"
                :size="11"
                :stroke-width="1.5"
              />
            </button>
          </span>
          <span class="bar">
            <span
              class="bar-in"
              :class="{
                'bar-done': t.status === 'done',
                'bar-fail': t.status === 'failed' || t.status === 'interrupted',
                'bar-cancelled': t.status === 'cancelled',
                'bar-paused': t.status === 'paused',
              }"
              :style="{ width: pctOf(t) + '%' }"
            ></span>
          </span>
        </div>
      </template>

      <div v-else class="empty">
        <Inbox :size="16" :stroke-width="1.5" class="empty-icon" />
        <span>{{ store.transfers.length ? "当前筛选下没有任务" : "暂无传输任务" }}</span>
      </div>
    </div>
  </section>
</template>

<style scoped>
.badge {
  height: 16px;
  min-width: 16px;
  padding: 0 4px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 8px;
  background: var(--c-accent-soft);
  color: var(--c-accent);
  font-size: 10px;
}
.segs {
  display: flex;
  gap: 2px;
  margin-left: var(--s-2);
}
/* 壳上已经有页签，筛选段直接贴左边即可 */
.segs-flush {
  margin-left: 0;
}
.seg {
  height: 22px;
  padding: 0 var(--s-2);
  border-radius: var(--r-xs);
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.seg:hover {
  background: var(--c-bg-hover);
}
.seg-on {
  background: var(--c-bg-active);
  color: var(--c-accent);
}
.link {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
  padding: 0 6px;
  height: 22px;
  border-radius: var(--r-xs);
}
.link:hover:not(:disabled) {
  background: var(--c-bg-hover);
  color: var(--c-accent);
}
.link:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.rows {
  flex: 1 1 auto;
}

.task {
  position: relative;
  display: grid;
  grid-template-columns: 16px minmax(120px, 1.1fr) minmax(100px, 1fr) auto 88px 44px;
  align-items: center;
  gap: var(--s-2);
  height: 44px;
  padding: 0 var(--pad-row-x) 2px;
  border-bottom: 1px solid var(--c-border-subtle);
}
.task:hover {
  background: var(--c-bg-hover);
}
.dir {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  border-radius: var(--r-xs);
}
.dir-down {
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
.dir-up {
  color: var(--c-success);
  background: var(--c-success-soft);
}
.tname {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: var(--fs-13);
}
.tname-t {
  min-width: 0;
}
.tcount {
  flex: none;
  padding: 0 4px;
  border-radius: var(--r-xs);
  background: var(--c-bg-sunken);
  color: var(--c-text-tertiary);
  font-size: 10px;
  line-height: 16px;
}
.tpath {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.tsize {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.tspeed {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  text-align: right;
}
.tact {
  display: flex;
  gap: 2px;
  justify-content: flex-end;
}
.mini {
  width: 18px;
  height: 18px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.mini:hover:not(:disabled) {
  background: var(--c-bg-sunken);
  color: var(--c-text-primary);
}
.mini:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}
.mini-retry:hover:not(:disabled) {
  color: var(--c-accent);
}
.tag {
  display: inline-flex;
  align-items: center;
  height: 18px;
  padding: 0 6px;
  border-radius: var(--r-xs);
  font-size: 10px;
  line-height: 1;
}
.tag-success {
  color: var(--c-success);
  background: var(--c-success-soft);
}
.tag-danger {
  color: var(--c-danger);
  background: var(--c-danger-soft);
}
.tag-warn {
  color: var(--c-warning);
  background: var(--c-warning-soft);
}
.tag-muted {
  color: var(--c-text-secondary);
  background: var(--c-bg-sunken);
}
.bar {
  position: absolute;
  left: var(--pad-row-x);
  right: var(--pad-row-x);
  bottom: 0;
  height: 2px;
  background: var(--c-bg-sunken);
  border-radius: 1px;
  overflow: hidden;
}
.bar-in {
  display: block;
  height: 100%;
  background: var(--c-accent);
  transition: width var(--dur-base) var(--ease);
}
.bar-done {
  background: var(--c-success);
}
.bar-fail {
  background: var(--c-danger);
}
.bar-paused {
  background: var(--c-warning);
}
.bar-cancelled {
  background: var(--c-text-secondary);
}

.empty {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 100%;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}
.empty-icon {
  color: var(--c-text-disabled);
}
</style>
