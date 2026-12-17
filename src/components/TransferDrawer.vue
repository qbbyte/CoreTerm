<script setup lang="ts">
import { ref, computed } from "vue";
import { ArrowUp, ArrowDown, GripVertical, X, Inbox, Pause, Play, RotateCw } from "lucide-vue-next";
import type { FailedFile } from "../types";
import {
  store,
  fmtSize,
  fmtSpeed,
  cancelTransfer,
  clearFinished,
  canRetryTransfer,
  pauseTransfer,
  pauseAllTransfers,
  resumePausedTransfer,
  resumeAllTransfers,
  retryFailedTransfers,
  retryTransfer,
  retryFailedFile,
  setTaskLimit,
  moveTransfer,
  transferBlockedReason,
} from "../store";
import { etaOf, labelOf, pctOf } from "../utils/transfer";

/** 由 DrawerShell 托管时隐藏标题行，标题与页签已经在壳上 */
defineProps<{ embedded?: boolean }>();

const filter = ref<"all" | "running" | "failed" | "done">("all");

/** 任务独立限速选项；0 表示跟随设置里的全局限速 */
const TASK_LIMIT_CHOICES = [
  { value: 0, label: "跟随" },
  { value: 512 * 1024, label: "512K" },
  { value: 1024 * 1024, label: "1M" },
  { value: 2 * 1024 * 1024, label: "2M" },
  { value: 5 * 1024 * 1024, label: "5M" },
];

function limitChoices(current: number) {
  if (!current || TASK_LIMIT_CHOICES.some((c) => c.value === current)) return TASK_LIMIT_CHOICES;
  return [...TASK_LIMIT_CHOICES, { value: current, label: `${Math.round(current / 1024)}K` }];
}

const dragId = ref<string | null>(null);
const dragOverId = ref<string | null>(null);

function onDragStart(e: DragEvent, id: string) {
  dragId.value = id;
  e.dataTransfer?.setData("text/plain", id);
  if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
}

function onDragOver(id: string) {
  if (dragId.value && dragId.value !== id) dragOverId.value = id;
}

function onDrop(targetId: string) {
  const from = dragId.value;
  dragId.value = null;
  dragOverId.value = null;
  if (from) moveTransfer(from, targetId);
}

function onDragEnd() {
  dragId.value = null;
  dragOverId.value = null;
}

function onLimitChange(id: string, e: Event) {
  const value = Number((e.target as HTMLSelectElement).value);
  void setTaskLimit(id, Number.isFinite(value) && value > 0 ? value : 0);
}

function retryFile(taskId: string, file: FailedFile) {
  void retryFailedFile(taskId, file);
}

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
  if (filter.value === "failed") return store.transfers.filter((t) => t.status === "failed");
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
const failedCount = computed(
  () => store.transfers.filter((t) => t.status === "failed" && !!t.source).length
);

function resumeAction() {
  if (filter.value === "failed") void retryFailedTransfers();
  else void resumeAllTransfers();
}

function pauseAll() {
  void pauseAllTransfers();
}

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
        <button class="seg" :class="{ 'seg-on': filter === 'failed' }" @click="filter = 'failed'">
          失败<span v-if="failedCount" class="seg-n tabular">{{ failedCount }}</span>
        </button>
        <button class="seg" :class="{ 'seg-on': filter === 'done' }" @click="filter = 'done'">
          已完成
        </button>
      </div>
      <span class="grow"></span>
      <!-- 四个批量动作打包成一组：面板窄到底时整组换到第二行，而不是每个字各占一行 -->
      <div class="tb-actions">
        <button
          class="link"
          :disabled="filter === 'failed' ? !failedCount : !resumableCount"
          @click="resumeAction"
        >
          {{ filter === "failed" ? "全部重试" : "全部继续" }}
        </button>
        <button
          class="link icon-link"
          :disabled="!runningCount"
          title="全部暂停"
          aria-label="全部暂停"
          @click="pauseAll"
        >
          <Pause :size="11" :stroke-width="1.5" />
        </button>
        <button class="link" :disabled="!cancelableCount" @click="cancelAll">全部取消</button>
        <button class="link" :disabled="!store.transfers.length" @click="clearFinished">
          清空已完成
        </button>
      </div>
    </div>

    <div class="scroll-y rows">
      <template v-if="list.length">
        <template v-for="t in list" :key="t.id">
          <div
            class="task"
            :title="`${t.name} · ${t.target}`"
            :class="{
              'drag-over': dragOverId === t.id && dragId !== t.id,
              dragging: dragId === t.id,
            }"
            @dragover.prevent="onDragOver(t.id)"
            @drop.prevent="onDrop(t.id)"
          >
            <span
              class="grip"
              draggable="true"
              title="拖动排序"
              @dragstart="onDragStart($event, t.id)"
              @dragend="onDragEnd"
            >
              <GripVertical :size="11" :stroke-width="1.5" />
            </span>
            <span class="dir" :class="t.dir === 'up' ? 'dir-up' : 'dir-down'">
              <component
                :is="t.dir === 'up' ? ArrowUp : ArrowDown"
                :size="12"
                :stroke-width="1.5"
              />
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
              <span>{{ t.status === "running" ? fmtSpeed(t.speed) : labelOf(t.status) }}</span>
              <span v-if="etaOf(t)" class="tspeed-eta">{{ etaOf(t) }}</span>
            </span>
            <span class="tact">
              <select
                v-if="t.status === 'running' || t.status === 'paused'"
                class="tlimit"
                :value="t.limit || 0"
                title="单任务限速（跟随 = 使用全局设置）"
                @click.stop
                @change="onLimitChange(t.id, $event)"
              >
                <option v-for="c in limitChoices(t.limit || 0)" :key="c.value" :value="c.value">
                  {{ c.label }}
                </option>
              </select>
              <span v-else class="tlimit tlimit-idle"></span>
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
          <div v-if="t.failedFiles?.length" class="failed-list">
            <div v-for="f in t.failedFiles" :key="f.source" class="failed-item">
              <span class="failed-name ellipsis" :title="`${f.source} → ${f.targetDir}`">
                {{ f.name }}
              </span>
              <span class="failed-err ellipsis" :title="f.error">{{ f.error }}</span>
              <button
                class="mini mini-retry"
                :title="transferBlockedReason(t.id) || '重试此文件（已完成的部分会跳过）'"
                :disabled="!!transferBlockedReason(t.id)"
                @click="retryFile(t.id, f)"
              >
                <RotateCw :size="11" :stroke-width="1.5" />
              </button>
            </div>
          </div>
        </template>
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
.icon-link {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  padding: 0;
}
.seg {
  display: inline-flex;
  align-items: center;
  gap: 3px;
}
.seg-n {
  padding: 0 3px;
  border-radius: 6px;
  background: var(--c-danger-soft);
  color: var(--c-danger);
  font-size: 9px;
  line-height: 12px;
}

/* 批量动作打包成一组：宽面板里还是贴着右边的一条，窄面板里整组换到第二行 */
.tb-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  margin-left: auto;
}

/* 工具面板窄到 430 以下（默认就是 268–380）：工具条整体换行，任务行砍掉次要列。
   不这么做的话，「全部继续」会在 268px 里被逐字折成五行 —— 中文没有断词点，
   不加 nowrap 就按字拆。 */
@container toolpanel (max-width: 430px) {
  .panel-toolbar {
    flex-wrap: wrap;
    height: auto;
    min-height: 32px;
    row-gap: 2px;
    padding-top: 4px;
    padding-bottom: 4px;
  }
  .tb-actions {
    width: 100%;
    justify-content: flex-end;
  }
  .task {
    grid-template-columns: 12px 16px minmax(0, 1fr) auto auto;
    gap: 6px;
  }
  /* 路径与速度进标题（悬停可看），单任务限速在这种宽度下没有位置，全局限速仍在设置里 */
  .tpath,
  .tspeed,
  .tlimit {
    display: none;
  }
  .failed-list {
    padding-left: 28px;
  }
}

.rows {
  flex: 1 1 auto;
}

.task {
  position: relative;
  display: grid;
  grid-template-columns: 12px 16px minmax(110px, 1.1fr) minmax(80px, 1fr) auto 96px auto;
  align-items: center;
  gap: var(--s-2);
  height: 44px;
  padding: 0 var(--pad-row-x) 2px;
  border-bottom: 1px solid var(--c-border-subtle);
}
.task:hover {
  background: var(--c-bg-hover);
}
.task.dragging {
  opacity: 0.45;
}
.task.drag-over {
  box-shadow: inset 0 2px 0 var(--c-accent);
}
.grip {
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--c-text-disabled);
  cursor: grab;
}
.grip:active {
  cursor: grabbing;
}
.task:hover .grip {
  color: var(--c-text-tertiary);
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
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 1px;
  font-size: var(--fs-11);
  line-height: 1.15;
  color: var(--c-text-tertiary);
  text-align: right;
}
.tspeed-eta {
  font-size: 9px;
  color: var(--c-text-disabled);
  white-space: nowrap;
}
.tact {
  display: flex;
  align-items: center;
  gap: 2px;
  justify-content: flex-end;
}
.tlimit {
  width: 54px;
  height: 20px;
  padding: 0 2px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-xs);
  background: var(--c-bg-sunken);
  color: var(--c-text-secondary);
  font-size: 10px;
}
.tlimit-idle {
  display: inline-block;
  border-color: transparent;
  background: transparent;
}
.failed-list {
  padding: 4px var(--pad-row-x) 6px 44px;
  border-bottom: 1px solid var(--c-border-subtle);
  background: var(--c-bg-sunken);
}
.failed-item {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  min-width: 0;
  height: 24px;
  font-size: var(--fs-11);
}
.failed-name {
  flex: 0 1 40%;
  color: var(--c-text-secondary);
}
.failed-err {
  flex: 1 1 auto;
  color: var(--c-danger);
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
