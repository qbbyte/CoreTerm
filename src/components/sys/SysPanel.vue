<script setup lang="ts">
/**
 * 资源监控页（抽屉里的第二个 tab）。
 *
 * 挂载即开始采样、卸载即停 —— 抽屉收起或切到传输队列时组件被 `v-if` 摘掉，
 * 远端那边就不会再有 /proc 读取。
 */

import { computed, onMounted, onUnmounted, watch } from "vue";

import { startSampling, stopSampling, store } from "../../store";
import SysCards from "./SysCards.vue";
import SysCores from "./SysCores.vue";
import SysDisks from "./SysDisks.vue";
import SysNet from "./SysNet.vue";

const stats = computed(() => store.sys.stats);
const error = computed(() => store.sys.error);
const connected = computed(() => Boolean(store.conn.sessionId));

const corePct = computed(() => stats.value?.corePct ?? []);
const disks = computed(() => stats.value?.disks ?? []);
/** 最忙的那个核心，写在区块标题右边，扫一眼就知道有没有单核打满 */
const busiest = computed(() => {
  const list = corePct.value;
  if (!list.length) return null;
  const max = Math.max(...list);
  return { idx: list.indexOf(max), v: max };
});

const uptime = computed(() => {
  const s = stats.value?.uptimeSecs ?? 0;
  const d = Math.floor(s / 86_400);
  const h = Math.floor((s % 86_400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d} 天 ${h} 小时`;
  if (h > 0) return `${h} 小时 ${m} 分`;
  return `${m} 分`;
});

/** 进程表只取前三条：面板高度有限，完整列表留给 title */
const procs = computed(() => (stats.value?.procs ?? []).slice(0, 3));

onMounted(() => startSampling());
onUnmounted(() => stopSampling());

// 切标签后是另一台机器，立刻重采一次，不等下一个 2 秒
watch(
  () => store.conn.sessionId,
  () => startSampling()
);
</script>

<template>
  <div class="sys">
    <div v-if="!connected" class="hint">连接一台主机后即可查看资源占用</div>
    <div v-else-if="!stats" class="hint">正在采样…</div>
    <div v-else-if="!stats.supported" class="hint">{{ stats.reason }}</div>

    <template v-else>
      <SysCards :stats="stats" />

      <section v-if="corePct.length" class="blk">
        <header class="blk-head">
          <span>各核心负载</span>
          <span class="meta tabular">
            {{ corePct.length }} 核
            <template v-if="busiest"
              >· 最忙 cpu{{ busiest.idx }} {{ Math.round(busiest.v) }}%</template
            >
          </span>
        </header>
        <SysCores :pct="corePct" />
      </section>

      <section v-if="disks.length" class="blk">
        <header class="blk-head">
          <span>分区</span>
          <span class="meta">{{ disks.length }} 个挂载点</span>
        </header>
        <SysDisks :disks="disks" />
      </section>

      <section class="blk">
        <header class="blk-head">
          <span>网络</span>
          <span class="meta">近 2 分钟</span>
        </header>
        <SysNet
          :rx="stats.netRx"
          :tx="stats.netTx"
          :rx-hist="store.sys.netRxHist"
          :tx-hist="store.sys.netTxHist"
          :rx-total="stats.netRxTotal"
          :tx-total="stats.netTxTotal"
        />
      </section>

      <!-- 进程做成三列表格：名字一列，CPU 与内存各一列右对齐 -->
      <section class="proc">
        <header class="proc-head">
          <span>进程</span>
          <span class="pnum">CPU</span>
          <span class="pnum">内存</span>
        </header>
        <ul v-if="procs.length" class="proc-list">
          <li v-for="p in procs" :key="p.pid" class="proc-row">
            <span class="pname ellipsis" :title="`${p.name}（pid ${p.pid}）`">{{ p.name }}</span>
            <span class="pnum tabular">{{ p.cpu.toFixed(1) }}%</span>
            <span class="pnum tabular">{{ p.mem.toFixed(1) }}%</span>
          </li>
        </ul>
        <p v-else class="proc-empty">无进程数据</p>
      </section>

      <div class="foot">
        <span>运行 {{ uptime }}</span>
        <span class="grow"></span>
        <span v-if="error" class="bad" :title="error">采样失败</span>
        <span v-else class="dim">每 2 秒采样</span>
      </div>
    </template>
  </div>
</template>

<style scoped>
.sys {
  display: flex;
  flex-direction: column;
  gap: var(--s-2);
  min-height: 0;
  padding: var(--s-2) var(--pad-panel-x) var(--s-1);
  background: var(--c-bg-subtle);
  /* 卡片按这一列的宽度重排，而不是按窗口宽度——同一套组件既可能在 320px
     的右侧面板里，也可能在更宽的浮层里 */
  container-type: inline-size;
  overflow-y: auto;
}

.foot {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: 18px;
  flex: 0 0 auto;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  white-space: nowrap;
}

/* ---------------- 区块（核心 / 分区 / 网络） ---------------- */
.blk {
  flex: 0 0 auto;
  padding: 5px var(--s-2) 7px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-md);
  background: var(--c-bg-surface);
}

.blk-head {
  display: flex;
  align-items: baseline;
  gap: var(--s-2);
  padding-bottom: 4px;
  margin-bottom: 4px;
  border-bottom: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}

.blk-head .meta {
  margin-left: auto;
  font-size: 10px;
  color: var(--c-text-tertiary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.dim {
  color: var(--c-text-tertiary);
}

/* ---------------- 进程表 ---------------- */
.proc {
  flex: 0 0 auto;
  padding: 6px var(--s-2) 4px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-md);
  background: var(--c-bg-surface);
}

.proc-head,
.proc-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 52px 52px;
  align-items: center;
  gap: var(--s-2);
}

.proc-head {
  height: 20px;
  font-size: 10px;
  color: var(--c-text-tertiary);
  border-bottom: 1px solid var(--c-border-subtle);
  margin-bottom: 2px;
}

.proc-list {
  list-style: none;
  margin: 0;
  padding: 0;
}

.proc-row {
  height: var(--h-row-file);
  font-size: var(--fs-12);
}
.proc-row:hover {
  background: var(--c-bg-hover);
}

.pname {
  min-width: 0;
  color: var(--c-text-primary);
}

.pnum {
  text-align: right;
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}

.proc-empty {
  margin: 0;
  padding: 8px 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  text-align: center;
}

.sep {
  width: 1px;
  height: 10px;
  background: var(--c-border-strong);
}

.bad {
  color: var(--c-danger);
}

.hint {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 1 1 auto;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}
</style>
