<script setup lang="ts">
/**
 * 单指标圆环。
 *
 * 用 `stroke-dasharray` + `stroke-dashoffset` 画进度弧，`rotate(-90deg)`
 * 把起点挪到 12 点，`stroke-linecap: round` 出圆头。
 *
 * 两个必须守住的细节：
 * 1. 数字**不能**放进 `<svg>`，否则会被 `rotate` 一起转歪；
 * 2. 百分比用等宽数字，否则 2% → 12% 时宽度跳动，整个环跟着抖。
 *
 * 尺寸走 `--ring-size`（缺省取 `size`），因此外层媒体查询可以直接调小，
 * SVG 会按 viewBox 等比缩放，线宽也一起缩，不用改 props。
 */

import { computed } from "vue";

const props = withDefaults(
  defineProps<{
    /** 0–100，超出会被夹紧 */
    pct: number;
    /** 设计尺寸，px */
    size?: number;
    /** 环的粗细（viewBox 单位，随整体等比缩放） */
    width?: number;
    /** 不传则按 80 / 92 自动分档 */
    tone?: "ok" | "warn" | "danger";
  }>(),
  { size: 84, width: 7 }
);

const radius = computed(() => (props.size - props.width) / 2);
const circumference = computed(() => 2 * Math.PI * radius.value);
const clamped = computed(() =>
  Math.min(100, Math.max(0, Number.isFinite(props.pct) ? props.pct : 0))
);
const offset = computed(() => circumference.value * (1 - clamped.value / 100));
const display = computed(() => Math.round(clamped.value));
/** 按位数收字号：一位数 22%、两位数 17.5%、三位数 14.5%，
    否则「71%」这种两位数会把内径撑满，数字和进度弧粘在一起。
    比例取的是"内径留白"而不是"塞满"：88px 环、线宽 9 时内径约 70px，
    两位数 17.5% ≈ 15.4px，上下左右各留 10px 以上，数字才浮在环中央。 */
const digits = computed(() =>
  clamped.value >= 100 ? "digits-3" : clamped.value >= 10 ? "digits-2" : "digits-1"
);

const toneClass = computed(() => {
  // 阈值放宽到 80 / 92：磁盘常年 70%+，按 70 分档会让每台机器一上来就发黄
  const t = props.tone ?? (clamped.value >= 92 ? "danger" : clamped.value >= 80 ? "warn" : "ok");
  return `tone-${t}`;
});
</script>

<template>
  <div class="gauge" :class="toneClass" :style="{ '--ring-base': `${size}px` }">
    <svg class="gauge-svg" :viewBox="`0 0 ${size} ${size}`" role="img" :aria-label="`${display}%`">
      <circle class="track" :cx="size / 2" :cy="size / 2" :r="radius" :stroke-width="width" />
      <circle
        class="bar"
        :class="{ full: clamped >= 100 }"
        :cx="size / 2"
        :cy="size / 2"
        :r="radius"
        :stroke-width="width"
        :stroke-dasharray="circumference"
        :stroke-dashoffset="offset"
      />
    </svg>
    <span class="val tabular" :class="digits">
      <slot>{{ display }}</slot><i class="unit">%</i>
    </span>
  </div>
</template>

<style scoped>
/* 类名不能叫 .ring：UnoCSS presetUno 里 `ring` 是 box-shadow 工具类，
   命中后每个环外面都会多出一圈淡蓝方框。 */
.gauge {
  position: relative;
  display: grid;
  place-items: center;
  flex: 0 0 auto;
  width: var(--ring-size, var(--ring-base));
  height: var(--ring-size, var(--ring-base));
}

.gauge-svg {
  display: block;
  width: 100%;
  height: 100%;
  /* 起点从 3 点挪到 12 点 */
  transform: rotate(-90deg);
}

.gauge circle {
  fill: none;
}

.track {
  stroke: var(--c-border-subtle);
}

.bar {
  stroke-linecap: round;
  transition:
    stroke-dashoffset var(--dur-base) var(--ease),
    stroke var(--dur-base) var(--ease);
}

/* 满环时圆头会在 12 点叠出一个小疙瘩，收成平头 */
.bar.full {
  stroke-linecap: butt;
}

.tone-ok .bar {
  stroke: var(--c-success);
}
.tone-ok .val {
  color: var(--c-success);
}

.tone-warn .bar {
  stroke: var(--c-warning);
}
.tone-warn .val {
  color: var(--c-warning);
}

.tone-danger .bar {
  stroke: var(--c-danger);
}
.tone-danger .val {
  color: var(--c-danger);
}

.val {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  /* 下限是给窄窗 44px 环兜底的：等比缩到 44px 时 17.5% 只剩 7.7px，
     再小就不是"留白"而是"看不清"了 */
  font-size: max(11px, calc(var(--ring-size, var(--ring-base)) * 0.22));
  font-weight: 600;
  line-height: 1;
  letter-spacing: -0.02em;
  font-variant-numeric: tabular-nums;
}

.val.digits-2 {
  font-size: max(10px, calc(var(--ring-size, var(--ring-base)) * 0.175));
}
.val.digits-3 {
  font-size: max(9px, calc(var(--ring-size, var(--ring-base)) * 0.145));
}

.unit {
  font-style: normal;
  font-size: 0.45em;
  margin-left: 1px;
  opacity: 0.6;
  transform: translateY(-0.12em);
}
</style>
