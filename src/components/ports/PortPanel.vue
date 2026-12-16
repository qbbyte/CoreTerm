<script setup lang="ts">
/**
 * 端口占用页（抽屉的第三个 tab）。
 *
 * 挂载即扫描、卸载即停。进程名在普通用户下往往看不全，这种情况界面
 * 只在工具条上提示一句，不把「—」当成"没有进程"。
 */

import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { RefreshCw } from "lucide-vue-next";

import { refreshPorts, startPortPolling, stopPortPolling, store } from "../../store";

const filter = ref<"all" | "tcp" | "udp">("all");

const all = computed(() => store.ports.entries);
const tcpCount = computed(() => all.value.filter((p) => p.proto.startsWith("tcp")).length);
const udpCount = computed(() => all.value.filter((p) => p.proto.startsWith("udp")).length);

const rows = computed(() => {
  if (filter.value === "tcp") return all.value.filter((p) => p.proto.startsWith("tcp"));
  if (filter.value === "udp") return all.value.filter((p) => p.proto.startsWith("udp"));
  return all.value;
});

const connected = computed(() => Boolean(store.conn.sessionId));
/** 只在真有数据时提示权限，空列表提示这个会误导 */
const showLimited = computed(() => store.ports.limited && all.value.length > 0);

function rowKey(p: { proto: string; port: number; pid: number; addr: string }) {
  return `${p.proto}-${p.port}-${p.pid}-${p.addr}`;
}

onMounted(() => startPortPolling());
onUnmounted(() => stopPortPolling());

// 切标签等于换了台机器，马上重扫，不等下一轮
watch(
  () => store.conn.sessionId,
  () => void refreshPorts()
);
</script>

<template>
  <div class="ports">
    <div class="bar">
      <div class="segs">
        <button class="seg" :class="{ on: filter === 'all' }" @click="filter = 'all'">
          全部 <span class="tabular">{{ all.length }}</span>
        </button>
        <button class="seg" :class="{ on: filter === 'tcp' }" @click="filter = 'tcp'">
          TCP <span class="tabular">{{ tcpCount }}</span>
        </button>
        <button class="seg" :class="{ on: filter === 'udp' }" @click="filter = 'udp'">
          UDP <span class="tabular">{{ udpCount }}</span>
        </button>
      </div>

      <span v-if="store.ports.source" class="src">来源 {{ store.ports.source }}</span>
      <span class="grow"></span>

      <span
        v-if="showLimited"
        class="limited"
        title="普通用户只能看到自己名下进程，用 root 连接可看全"
      >
        进程名需 root
      </span>

      <button
        class="refresh"
        :class="{ busy: store.ports.loading }"
        title="立即刷新"
        @click="refreshPorts()"
      >
        <RefreshCw :size="12" :stroke-width="1.5" />
      </button>
    </div>

    <div v-if="!connected" class="hint">连接一台主机后即可查看端口占用</div>
    <div v-else-if="store.ports.error && !rows.length" class="hint">
      {{ store.ports.error }}
    </div>
    <div v-else-if="!rows.length" class="hint">
      {{ store.ports.loading ? "正在扫描…" : "没有监听中的端口" }}
    </div>

    <div v-else class="scroll-y list">
      <div v-for="p in rows" :key="rowKey(p)" class="row">
        <span class="port tabular">{{ p.port }}</span>
        <span class="proto" :class="p.proto.startsWith('udp') ? 'is-udp' : 'is-tcp'">
          {{ p.proto }}
        </span>
        <span class="addr mono ellipsis" :title="p.addr">{{ p.addr }}</span>
        <span
          class="proc ellipsis"
          :title="p.process ? `${p.process}（pid ${p.pid}）` : '未知：可能需要 root 权限'"
        >
          {{ p.process || "—" }}
          <span v-if="p.pid" class="pid tabular">{{ p.pid }}</span>
        </span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ports {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--c-bg-subtle);
}

.bar {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  flex: 0 0 auto;
  height: 30px;
  padding: 0 var(--pad-panel-x);
}

.segs {
  display: flex;
  gap: 2px;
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
.on {
  background: var(--c-accent-soft);
  color: var(--c-accent);
  font-weight: 600;
}

.src {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}

.limited {
  font-size: var(--fs-11);
  color: var(--c-warning);
}

.refresh {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: var(--r-xs);
  color: var(--c-text-tertiary);
}
.refresh:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.refresh.busy {
  opacity: 0.5;
}

.list {
  flex: 1 1 auto;
  background: var(--c-bg-surface);
}

.row {
  display: grid;
  /* 端口和协议按内容给宽，地址定宽（超长省略），进程吃掉剩余空间 */
  grid-template-columns: 52px 46px 150px minmax(120px, 1fr);
  align-items: center;
  gap: var(--s-2);
  height: 26px;
  padding: 0 var(--pad-panel-x);
  border-bottom: 1px solid var(--c-border-subtle);
  font-size: var(--fs-12);
}
.row:hover {
  background: var(--c-bg-hover);
}

.port {
  text-align: right;
  font-weight: 600;
  color: var(--c-text-primary);
}

.proto {
  justify-self: start;
  font-size: 10px;
  padding: 1px 6px;
  border-radius: var(--r-xs);
  text-align: center;
}
.is-tcp {
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
.is-udp {
  color: var(--c-success);
  background: var(--c-success-soft);
}

.addr {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}

.proc {
  display: flex;
  align-items: baseline;
  gap: 5px;
  min-width: 0;
  color: var(--c-text-primary);
}

.pid {
  font-size: 10px;
  color: var(--c-text-tertiary);
}

.hint {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 1 1 auto;
  padding: 0 var(--pad-panel-x);
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
  text-align: center;
  background: var(--c-bg-surface);
}
</style>
