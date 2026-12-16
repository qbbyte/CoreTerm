<script setup lang="ts">
/**
 * 网络：下行 / 上行速率 + 最近两分钟的走势。
 *
 * 两条线共用一个纵轴（都按"当前窗口最大值"归一），所以上下行能直接比高低；
 * 各自归一虽然曲线更好看，但会把 20KB/s 的上传画得和 20MB/s 的下载一样高。
 */

import { computed } from "vue";

import { fmtSize, fmtSpeed } from "../../store";

const props = defineProps<{
  rx: number;
  tx: number;
  rxHist: number[];
  txHist: number[];
  rxTotal: number;
  txTotal: number;
}>();

/** 纵轴上限：取两条线的峰值，空窗口时给 1 避免除零 */
const peak = computed(() => Math.max(1, ...props.rxHist, ...props.txHist));

/** 100×30 的折线点串；点少时直接画在右侧，避免半个屏幕是空白 */
function points(series: number[]): string {
  const n = series.length;
  if (n === 0) return "";
  const step = n > 1 ? 100 / (n - 1) : 0;
  const offset = 100 - step * (n - 1);
  return series
    .map((v, i) => {
      const x = offset + step * i;
      const y = 30 - (v / peak.value) * 28 - 1;
      return `${x.toFixed(2)},${y.toFixed(2)}`;
    })
    .join(" ");
}

/** 面积版：折线 + 收口到基线，用于下行填充 */
function area(series: number[]): string {
  const p = points(series);
  if (!p) return "";
  const first = p.split(" ")[0].split(",")[0];
  const last = p.split(" ").slice(-1)[0].split(",")[0];
  return `M${first},30 L${p.replaceAll(" ", " L")} L${last},30 Z`;
}

const rxLine = computed(() => points(props.rxHist));
const rxArea = computed(() => area(props.rxHist));
const txLine = computed(() => points(props.txHist));

/** 峰值标注，让人一眼知道这套曲线量级 */
const peakText = computed(() => (peak.value > 1 ? `峰值 ${fmtSpeed(peak.value)}` : "峰值 —"));
</script>

<template>
  <div class="net">
    <div class="rates">
      <span class="rate">
        <span class="arrow down">↓</span>
        <strong class="tabular">{{ fmtSpeed(rx) }}</strong>
      </span>
      <span class="rate">
        <span class="arrow up">↑</span>
        <strong class="tabular">{{ fmtSpeed(tx) }}</strong>
      </span>
      <span class="peak tabular" :title="'窗口内峰值'">{{ peakText }}</span>
    </div>

    <svg class="spark" viewBox="0 0 100 30" preserveAspectRatio="none" aria-hidden="true">
      <path v-if="rxArea" :d="rxArea" class="fill" />
      <polyline v-if="rxLine" :points="rxLine" class="line rx" />
      <polyline v-if="txLine" :points="txLine" class="line tx" />
    </svg>

    <div class="totals">
      <span class="tabular">累计 ↓ {{ fmtSize(rxTotal) }}</span>
      <span class="tabular">↑ {{ fmtSize(txTotal) }}</span>
      <span class="legend"> <i class="dot rx"></i>下行 <i class="dot tx"></i>上行 </span>
    </div>
  </div>
</template>

<style scoped>
.net {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.rates {
  display: flex;
  align-items: baseline;
  gap: var(--s-3);
}

.rate {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  font-size: var(--fs-15);
  color: var(--c-text-primary);
}

.arrow {
  font-size: var(--fs-12);
}
.arrow.down {
  color: var(--c-accent);
}
.arrow.up {
  color: var(--c-success);
}

.peak {
  margin-left: auto;
  font-size: 10px;
  color: var(--c-text-tertiary);
}

.spark {
  width: 100%;
  height: 34px;
  display: block;
  border-radius: var(--r-xs);
  background: var(--c-inlay);
}

.fill {
  fill: var(--c-accent);
  opacity: 0.14;
}

.line {
  fill: none;
  stroke-width: 1.4;
  stroke-linejoin: round;
  stroke-linecap: round;
  vector-effect: non-scaling-stroke;
}
.line.rx {
  stroke: var(--c-accent);
}
.line.tx {
  stroke: var(--c-success);
}

.totals {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  font-size: 10px;
  color: var(--c-text-tertiary);
  white-space: nowrap;
}

.legend {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-left: auto;
}

.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  display: inline-block;
}
.dot.rx {
  background: var(--c-accent);
  margin-left: 4px;
}
.dot.tx {
  background: var(--c-success);
  margin-left: 6px;
}
</style>
