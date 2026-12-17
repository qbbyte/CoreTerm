<script setup lang="ts">
/**
 * 四行资源指标：负载 / CPU / 内存 / 磁盘。
 *
 * 纯展示：只吃 `SysStats`，不自己发请求。
 *
 * 为什么是四行而不是四张卡片：面板宽度常在 320–460px，四张大卡片纵向排开
 * 每个要 100px 以上，第一屏只看得到这四个数字，下面的核心负载 / 分区 / 网络
 * 全被推出视口。改成一行一个指标（环 + 名称 + 主值 + 说明）后整块约 190px，
 * 一屏能看完监控页该看的东西；宽度富余时按两列排，不再把一行拉成一整屏。
 */

import { computed } from "vue";

import type { SysStats } from "../../types";
import SysRing from "./SysRing.vue";

const props = defineProps<{ stats: SysStats }>();

function ratio(used: number, total: number) {
  return total ? Math.min(100, Math.max(0, (used / total) * 100)) : 0;
}

/** 卡片上的紧凑体积：`5.2GB` / `512MB`，比 fmtSize 更适合当主值 */
function compact(n: number) {
  const g = n / 1024 ** 3;
  if (g >= 1) return `${g.toFixed(1)}GB`;
  return `${Math.round(n / 1024 ** 2)}MB`;
}

const cores = computed(() => props.stats.cores || 1);
const load = computed(() => props.stats.load[0] ?? 0);
/** 用 1 分钟负载除以核数，近似"排队程度"，和百分比同一个语义 */
const loadPct = computed(() => Math.min(100, (load.value / cores.value) * 100));
const loadText = computed(() => {
  if (loadPct.value >= 92) return "负载很高";
  if (loadPct.value >= 80) return "负载偏高";
  return "运行流畅";
});

const memPct = computed(() => ratio(props.stats.memUsed, props.stats.memTotal));
const memText = computed(
  () => `${compact(props.stats.memUsed)} / ${compact(props.stats.memTotal)}`
);
const swapText = computed(() =>
  props.stats.swapTotal > 0
    ? `交换 ${compact(props.stats.swapUsed)} / ${compact(props.stats.swapTotal)}`
    : "无交换分区"
);

const disk = computed(() => props.stats.disks[0] ?? null);
const diskPct = computed(() => (disk.value ? ratio(disk.value.used, disk.value.total) : 0));
const diskText = computed(() =>
  disk.value ? `${compact(disk.value.used)} / ${compact(disk.value.total)}` : "—"
);
const diskLabel = computed(() => (disk.value ? `磁盘 ${disk.value.mount}` : "磁盘"));
/** 一行放不下设备名与挂载细节，塞进 tooltip */
const diskTip = computed(() =>
  disk.value
    ? `${disk.value.fs} → ${disk.value.mount}\n已用 ${compact(disk.value.used)} / ${compact(
        disk.value.total
      )}\n可用 ${compact(disk.value.avail)}`
    : "磁盘"
);

interface Row {
  key: string;
  label: string;
  /** 主值：一眼要看到的那个数 */
  value: string;
  /** 补充说明，宽度不够时先省略 */
  meta: string;
  pct: number;
  tip: string;
}

const rows = computed<Row[]>(() => [
  {
    key: "load",
    label: "负载",
    value: loadText.value,
    meta: `${load.value.toFixed(2)} · ${cores.value} 核`,
    pct: loadPct.value,
    tip: `1 分钟平均负载 ${load.value.toFixed(2)}，${cores.value} 核`,
  },
  {
    key: "cpu",
    label: "CPU",
    value: `${cores.value} 核心`,
    meta: `${props.stats.cpuPct.toFixed(1)}% 使用中`,
    pct: props.stats.cpuPct,
    tip: `CPU 占用 ${props.stats.cpuPct.toFixed(1)}%，${cores.value} 核`,
  },
  {
    key: "mem",
    label: "内存",
    value: memText.value,
    meta: swapText.value,
    pct: memPct.value,
    tip: `内存 ${memText.value}，可用 ${compact(props.stats.memAvail)}，缓存 ${compact(
      props.stats.memCached
    )}，${swapText.value}`,
  },
  {
    key: "disk",
    label: diskLabel.value,
    value: diskText.value,
    meta: disk.value ? `可用 ${compact(disk.value.avail)}` : "无分区数据",
    pct: diskPct.value,
    tip: diskTip.value,
  },
]);
</script>

<template>
  <div class="res">
    <div class="rows">
      <article v-for="r in rows" :key="r.key" class="row" :title="r.tip">
        <SysRing :pct="r.pct" :size="40" :width="4" />
        <span class="label ellipsis">{{ r.label }}</span>
        <strong class="val tabular ellipsis">{{ r.value }}</strong>
        <span class="meta tabular ellipsis">{{ r.meta }}</span>
      </article>
    </div>
  </div>
</template>

<style scoped>
.res {
  padding: 2px var(--s-2);
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-md);
  background: var(--c-bg-surface);
  /* 面板是纵向 flex，这一块不能被压扁 */
  flex: 0 0 auto;
  /* 按这一列的宽度重排（同一套组件既在 320px 面板里，也可能在更宽的浮层里）。
     容器放在外层、网格放里层：容器不能查询自己 */
  container-type: inline-size;
}

.rows {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
}

.row {
  display: grid;
  /* 主值按内容占宽、说明吃掉剩余：窄列里先省略的是说明，不是那个数 */
  grid-template-columns: 40px 34px minmax(0, auto) minmax(0, 1fr);
  align-items: center;
  gap: var(--s-2);
  min-height: 44px;
  /* 行间只留一条极淡的分隔，不做成四张卡片：卡片边框在窄列里太吵 */
  border-top: 1px solid var(--c-border-subtle);
}

.row:first-child {
  border-top: 0;
}

.row:hover {
  background: var(--c-bg-hover);
}

.label {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  letter-spacing: 0.02em;
  white-space: nowrap;
}

.val {
  min-width: 0;
  font-size: var(--fs-13);
  font-weight: 600;
  color: var(--c-text-primary);
  white-space: nowrap;
}

.meta {
  min-width: 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  text-align: right;
  white-space: nowrap;
}

/* 宽面板（浮层 / 大屏侧栏）：两列排，别把一行拉到一千多像素宽 */
@container (min-width: 620px) {
  .rows {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    column-gap: var(--s-3);
  }

  /* 两列时第一视觉行（前两条）没有上方分隔线 */
  .row:nth-child(-n + 2) {
    border-top: 0;
  }
}

/* 极窄（内容宽 ≤300px）：说明文字让位，环和主值留着 */
@container (max-width: 300px) {
  .row {
    grid-template-columns: 40px 34px minmax(0, 1fr);
  }

  .meta {
    display: none;
  }
}
</style>
