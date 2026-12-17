<script setup lang="ts">
/**
 * 容器页（工具面板的「容器」标签）：列 Docker 容器，点一行看日志尾巴。
 *
 * 只读：不启动、不停止、不删。`docker exec` 进容器要另开一条 PTY 会话，这一版没做，
 * 页面底部把这条限制写出来，省得有人找按钮。
 *
 * 没装 docker / 没权限时整块收成一句原因 —— 空列表会让人以为「机器上没容器」。
 */

import { computed, onMounted, ref, watch } from "vue";
import { Boxes, RefreshCw } from "lucide-vue-next";

import {
  containers,
  containersError,
  containersLoading,
  dockerLogsCache,
  loadContainerLogs,
  refreshContainers,
  resetContainers,
  store,
} from "../../store";

const connected = computed(() => Boolean(store.conn.sessionId));
/** 展开了日志的那个容器名；同时只开一个，免得一屏里到处是滚动区 */
const open = ref("");

const running = computed(
  () => (containers.value?.items ?? []).filter((c) => c.state === "running").length
);

function toggle(name: string) {
  if (open.value === name) {
    open.value = "";
    return;
  }
  open.value = name;
  void loadContainerLogs(name);
}

onMounted(() => {
  if (connected.value) void refreshContainers();
});

watch(
  () => store.conn.sessionId,
  (id) => {
    open.value = "";
    if (id) void refreshContainers();
    else resetContainers();
  }
);
</script>

<template>
  <div class="dk">
    <div class="bar">
      <Boxes :size="13" :stroke-width="1.5" class="bar-ico" />
      <span class="bar-title">容器</span>
      <span v-if="containers?.available" class="bar-n tabular">
        {{ running }} 运行 / {{ containers.items.length }} 个
      </span>
      <span class="grow"></span>
      <button
        class="refresh"
        :class="{ busy: containersLoading }"
        title="刷新容器列表"
        @click="refreshContainers()"
      >
        <RefreshCw :size="12" :stroke-width="1.5" />
      </button>
    </div>

    <div v-if="!connected" class="hint">连接一台主机后即可查看容器（本地标签没有远端可查）</div>
    <div v-else-if="containersError" class="hint">{{ containersError }}</div>
    <div v-else-if="!containers" class="hint">
      {{ containersLoading ? "正在读容器列表…" : "还没有结果" }}
    </div>
    <!-- docker 不可用：说清原因，不摆空表 -->
    <div v-else-if="!containers.available" class="hint">{{ containers.error }}</div>
    <div v-else-if="!containers.items.length" class="hint">
      这台机器上没有容器（`docker ps -a` 为空）
    </div>

    <div v-else class="scroll-y list">
      <div
        v-for="c in containers.items"
        :key="c.id"
        class="row"
        :class="{ on: open === c.name }"
        @click="toggle(c.name)"
      >
        <div class="row-main">
          <div class="row-top">
            <span class="dot" :class="c.state === 'running' ? 'ok' : ''"></span>
            <span class="row-name ellipsis">{{ c.name }}</span>
            <span class="row-state">{{ c.state }}</span>
          </div>
          <div class="row-sub ellipsis" :title="`${c.image} · ${c.status}`">
            {{ c.image }} · {{ c.status }}
          </div>
          <div v-if="c.ports" class="row-ports mono ellipsis" :title="c.ports">{{ c.ports }}</div>
        </div>

        <div v-if="open === c.name" class="logs" @click.stop>
          <p v-if="dockerLogsCache.get(c.name)?.loading" class="logs-note">正在读日志…</p>
          <p v-else-if="dockerLogsCache.get(c.name)?.error" class="logs-note err">
            {{ dockerLogsCache.get(c.name)?.error }}
          </p>
          <pre v-else class="logs-body">{{
            dockerLogsCache.get(c.name)?.text || "（没有输出）"
          }}</pre>
          <div class="logs-foot">
            <button class="logs-re" @click="loadContainerLogs(c.name, true)">重新读取</button>
            <span class="logs-tip">最近 200 行，最长 32 KB</span>
          </div>
        </div>
      </div>

      <p class="foot">
        只读：不启动 / 停止 / 删除容器。要看实时输出或进容器，在终端里用
        <span class="mono">docker logs -f</span> / <span class="mono">docker exec -it</span>。
      </p>
    </div>
  </div>
</template>

<style scoped>
.dk {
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
.bar-n {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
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
  padding: 6px var(--s-3);
  border-bottom: 1px solid var(--c-border-subtle);
  cursor: default;
}
.row:hover {
  background: var(--c-bg-hover);
}
.row.on {
  background: var(--c-bg-subtle);
}
.row-top {
  display: flex;
  align-items: baseline;
  gap: 6px;
}
.dot {
  flex: 0 0 auto;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--c-text-tertiary);
}
.dot.ok {
  background: var(--c-success);
}
.row-name {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.row-state {
  flex: 0 0 auto;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.row-sub {
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.row-ports {
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}

.logs {
  margin-top: 6px;
  background: var(--c-bg-sunken);
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-sm);
}
.logs-body {
  max-height: 240px;
  margin: 0;
  padding: 6px 8px;
  overflow: auto;
  font-family: var(--font-mono, ui-monospace, monospace);
  font-size: 10px;
  line-height: 1.5;
  color: var(--c-text-secondary);
  white-space: pre-wrap;
  word-break: break-all;
}
.logs-note {
  margin: 0;
  padding: 6px 8px;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.logs-note.err {
  color: var(--c-danger);
}
.logs-foot {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  padding: 4px 8px;
  border-top: 1px solid var(--c-border-subtle);
}
.logs-re {
  font: inherit;
  font-size: var(--fs-11);
  color: var(--c-accent);
}
.logs-tip {
  font-size: var(--fs-11);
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
