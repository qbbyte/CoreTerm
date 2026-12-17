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
import { Boxes, CornerDownRight, Radio, RefreshCw } from "lucide-vue-next";

import {
  containers,
  containersError,
  containersLoading,
  dockerLogsCache,
  loadContainerLogs,
  openContainerTab,
  refreshContainers,
  resetContainers,
  store,
  tailContainerLogs,
} from "../../store";

const connected = computed(() => Boolean(store.conn.sessionId));
/** 展开了日志的那个容器名；同时只开一个，免得一屏里到处是滚动区 */
const open = ref("");

/** 筛选：名字 / 镜像 / 端口都参与匹配，容器一多就不用拿眼睛扫 */
const q = ref("");

const running = computed(
  () => (containers.value?.items ?? []).filter((c) => c.state === "running").length
);

const items = computed(() => {
  const all = containers.value?.items ?? [];
  const key = q.value.trim().toLowerCase();
  if (!key) return all;
  return all.filter(
    (c) =>
      c.name.toLowerCase().includes(key) ||
      c.image.toLowerCase().includes(key) ||
      c.ports.toLowerCase().includes(key)
  );
});

/** 宿主机标签的名字：容器标签的标题要能看出「哪台机器上的容器」 */
const hostName = computed(
  () => store.tabs.find((t) => t.id === store.activeTab)?.name ?? store.conn.banner
);

function toggle(name: string) {
  if (open.value === name) {
    open.value = "";
    return;
  }
  open.value = name;
  void loadContainerLogs(name);
}

/** 进容器：借当前宿主机会话的连接开一条新标签，不重新认证 */
function enter(name: string) {
  openContainerTab(store.conn.sessionId, hostName.value, name);
}

/** 实时跟随：切到「服务日志」页并以容器模式跟读（`docker logs -f`） */
function follow(name: string) {
  void tailContainerLogs(store.conn.sessionId, name);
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
      <input
        v-if="containers?.available && containers.items.length"
        v-model="q"
        class="search"
        placeholder="筛选"
        spellcheck="false"
        title="按容器名 / 镜像 / 端口筛选"
      />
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
    <!-- 有容器但筛选没命中：别让人以为列表空了 -->
    <div v-else-if="!items.length" class="hint">没有匹配「{{ q }}」的容器。</div>

    <div v-else class="scroll-y list">
      <div
        v-for="c in items"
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
            <!-- 只有跑着的容器能 exec；停着的给按钮点了也只会得到一句报错 -->
            <button
              v-if="c.state === 'running'"
              class="enter"
              title="在容器里开一个交互 shell（新标签，复用这条连接）"
              @click.stop="enter(c.name)"
            >
              <CornerDownRight :size="11" :stroke-width="1.5" />
              进容器
            </button>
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
            <button
              v-if="c.state === 'running'"
              class="logs-re"
              title="切到「服务日志」页跟读这个容器（docker logs -f）"
              @click="follow(c.name)"
            >
              <Radio :size="10" :stroke-width="1.8" />
              实时跟随
            </button>
            <span class="logs-tip">最近 200 行，最长 32 KB</span>
          </div>
        </div>
      </div>

      <p class="foot">
        只读：不启动 / 停止 / 删除容器。「进容器」是在容器里开一个交互 shell 的新标签， 共用这条 SSH
        连接；容器里没有 SFTP，要看文件切回宿主机会话。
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
/* 筛选框：只在真有容器时出现，窄面板留给它一半宽度就够 */
.search {
  flex: 0 1 96px;
  min-width: 52px;
  height: 20px;
  padding: 0 6px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-xs);
  background: var(--c-bg-surface);
  font: inherit;
  font-size: var(--fs-11);
  color: var(--c-text-primary);
}
.search:focus {
  border-color: var(--c-accent);
  outline: none;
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
/* 进容器：默认淡淡的，行悬停才明显 —— 一行里最常做的是看，不是进 */
.enter {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  gap: 3px;
  height: 18px;
  padding: 0 5px;
  margin-left: 2px;
  font: inherit;
  font-size: 10px;
  color: var(--c-text-tertiary);
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-xs);
  opacity: 0;
}
.row:hover .enter,
.enter:focus-visible {
  opacity: 1;
}
.enter:hover {
  color: var(--c-accent);
  border-color: var(--c-border-strong);
  background: var(--c-accent-soft);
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
