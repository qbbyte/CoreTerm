<script setup lang="ts">
/**
 * 体检页（工具面板的「体检」标签）：四项「有没有欠账」的结论。
 *
 * 存在的理由：磁盘在监控页、端口在网络页、失败的服务平时没人看。真出事之前，
 * 运维通常只想知道「这台现在有没有欠账」。这一页只报事实、给一句怎么办，
 * 不动手修 —— 修要人看着做。
 *
 * 不轮询：四项按天变，每 10 秒跑 `systemctl --failed` 只会让人误以为是实时监控。
 */

import { computed, onMounted, watch } from "vue";
import { RefreshCw, ShieldAlert, ShieldCheck, Stethoscope } from "lucide-vue-next";

import {
  checkup,
  checkupError,
  checkupLoading,
  refreshCheckup,
  resetCheckup,
  store,
} from "../../store";

const connected = computed(() => Boolean(store.conn.sessionId));

/** 一句话结论的口气：有问题就说得重一点，没问题就别啰嗦 */
const badge = computed(() => {
  const n = checkup.value?.issues ?? 0;
  if (!checkup.value) return "";
  if (!n) return "全部正常";
  return `${n} 项需要注意`;
});

function levelLabel(level: string) {
  if (level === "bad") return "要处理";
  if (level === "warn") return "留意";
  if (level === "unknown") return "查不到";
  return "正常";
}

onMounted(() => {
  if (connected.value) void refreshCheckup();
});

// 切标签等于换了台机器，马上重扫
watch(
  () => store.conn.sessionId,
  (id) => {
    if (id) void refreshCheckup();
    else resetCheckup();
  }
);
</script>

<template>
  <div class="ck">
    <div class="bar">
      <Stethoscope :size="13" :stroke-width="1.5" class="bar-ico" />
      <span class="bar-title">服务器体检</span>
      <span v-if="checkup" class="bar-badge" :class="checkup.issues ? 'has' : 'none'">
        {{ badge }}
      </span>
      <span class="grow"></span>
      <button
        class="refresh"
        :class="{ busy: checkupLoading }"
        title="重新体检"
        @click="refreshCheckup()"
      >
        <RefreshCw :size="12" :stroke-width="1.5" />
      </button>
    </div>

    <div v-if="!connected" class="hint">连接一台主机后即可体检（本地标签没有远端可查）</div>
    <div v-else-if="checkupError" class="hint">{{ checkupError }}</div>
    <div v-else-if="!checkup" class="hint">
      {{ checkupLoading ? "正在体检…" : "还没有结果" }}
    </div>

    <div v-else class="scroll-y list">
      <div v-for="it in checkup.items" :key="it.id" class="row" :class="`lv-${it.level}`">
        <span class="row-ico">
          <ShieldAlert
            v-if="it.level === 'bad' || it.level === 'warn'"
            :size="12"
            :stroke-width="1.6"
          />
          <ShieldCheck v-else :size="12" :stroke-width="1.6" />
        </span>
        <div class="row-main">
          <div class="row-top">
            <span class="row-title ellipsis">{{ it.title }}</span>
            <span class="row-lv">{{ levelLabel(it.level) }}</span>
          </div>
          <div v-if="it.detail" class="row-detail ellipsis" :title="it.detail">{{ it.detail }}</div>
          <div v-if="it.hint" class="row-hint">{{ it.hint }}</div>
        </div>
      </div>

      <p class="foot">
        只读检查：失败的服务、待重启、最满的分区（≥80% 留意 / ≥90% 要处理）、时间同步。
        阈值是写死的经验值，不当成结论。
      </p>
    </div>
  </div>
</template>

<style scoped>
.ck {
  display: flex;
  flex-direction: column;
  min-height: 0;
  height: 100%;
}

.bar {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  gap: var(--s-2);
  height: 32px;
  padding: 0 var(--s-3);
  border-bottom: 1px solid var(--c-border-subtle);
}
.bar-ico {
  color: var(--c-accent);
}
.bar-title {
  font-size: var(--fs-12);
  color: var(--c-text-secondary);
}
.bar-badge {
  padding: 0 6px;
  border-radius: 9px;
  font-size: var(--fs-11);
  line-height: 16px;
}
.bar-badge.has {
  color: var(--c-danger);
  background: var(--c-danger-soft);
}
.bar-badge.none {
  color: var(--c-success);
  background: var(--c-bg-hover);
}
.grow {
  flex: 1 1 auto;
}
.refresh {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  color: var(--c-text-tertiary);
  border-radius: var(--r-xs);
}
.refresh:hover {
  color: var(--c-text-primary);
  background: var(--c-bg-hover);
}
.refresh.busy {
  animation: spin 1s linear infinite;
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

.hint {
  padding: var(--s-3);
  font-size: var(--fs-12);
  line-height: 1.6;
  color: var(--c-text-tertiary);
}

.list {
  flex: 1 1 auto;
  min-height: 0;
}
.row {
  display: flex;
  gap: var(--s-2);
  padding: 7px var(--s-3);
  border-bottom: 1px solid var(--c-border-subtle);
}
.row-ico {
  flex: 0 0 auto;
  padding-top: 2px;
  color: var(--c-text-tertiary);
}
.lv-bad .row-ico {
  color: var(--c-danger);
}
.lv-warn .row-ico {
  color: var(--c-warning);
}
.lv-ok .row-ico {
  color: var(--c-success);
}
.row-main {
  flex: 1 1 auto;
  min-width: 0;
}
.row-top {
  display: flex;
  align-items: baseline;
  gap: var(--s-2);
}
.row-title {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.row-lv {
  flex: 0 0 auto;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.lv-bad .row-lv {
  color: var(--c-danger);
}
.lv-warn .row-lv {
  color: var(--c-warning);
}
.row-detail {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.row-hint {
  margin-top: 2px;
  font-size: var(--fs-11);
  line-height: 1.5;
  color: var(--c-text-tertiary);
}

.foot {
  margin: 0;
  padding: var(--s-2) var(--s-3) var(--s-3);
  font-size: var(--fs-11);
  line-height: 1.6;
  color: var(--c-text-tertiary);
}
</style>
