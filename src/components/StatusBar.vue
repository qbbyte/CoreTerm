<script setup lang="ts">
import { computed, ref } from "vue";
import { Check } from "lucide-vue-next";
import { store, findSessionMeta, fmtSpeed, openSysPanel, setSessionEncoding } from "../store";
import { TERM_ENCODINGS, encodingLabel, normalizeEncoding } from "../utils/encoding";

const label = computed(() => {
  switch (store.conn.status) {
    case "online":
      return "已连接";
    case "connecting":
      return "连接中";
    case "error":
      return "连接失败";
    default:
      return "未连接";
  }
});

const dotClass = computed(() => {
  switch (store.conn.status) {
    case "online":
      return "dot-online";
    case "connecting":
      return "dot-connecting";
    default:
      return "dot-offline";
  }
});

const speed = computed(() => {
  const total = store.transfers
    .filter((t) => t.status === "running")
    .reduce((a, t) => a + t.speed, 0);
  return total > 0 ? fmtSpeed(total) : "—";
});

/**
 * 状态栏只放「此刻有信息量」的东西。
 * 没连上时右侧四项（SFTP / 字符集 / 尺寸 / 速度）本来全是「—」，四个破折号并排
 * 既占地方又没得读，索性整组不渲染，底栏只剩左边那句「未连接」。
 */
const online = computed(() => store.conn.status === "online");
const hasTraffic = computed(() => speed.value !== "—");

/** 当前标签的会话，标签 id 就是会话 id；临时会话与本地终端也要能查到 */
const activeSession = computed(() =>
  store.activeTab ? (findSessionMeta(store.activeTab) ?? null) : null
);

/**
 * SFTP 真实状态取代原来永远为空的延迟占位。
 * 空串表示「不显示」：本地终端没有 SFTP（`store.sftp` 还可能是上一台机器的残留），
 * SSH 会话在 SFTP 通道真起来之前也不该摆一个破折号 —— 没有信息就不占位置。
 */
const sftpLabel = computed(() => {
  if (activeSession.value?.kind === "local") return "";
  switch (store.sftp.status) {
    case "ready":
      return "SFTP 就绪";
    case "loading":
      return "SFTP 连接中";
    case "error":
      return "SFTP 不可用";
    default:
      return "";
  }
});

/**
 * 状态栏最该回答"我连的是哪台机器"。端口只有非 22 时才写出来，
 * 免得每台都拖一条 :22 占位。
 */
const hostLabel = computed(() => {
  const s = activeSession.value;
  if (!s) return "";
  // 本地终端没有地址，写清"本机 + 哪个 shell"就够了
  if (s.kind === "local") return `本机 · ${s.name}`;
  return `${s.user}@${s.host}${s.port && s.port !== 22 ? `:${s.port}` : ""}`;
});

/**
 * 状态栏只做"缩略"：看过一次资源面板后留下最后一次读数，
 * 不为了这两个数字额外开采样。点它直接跳到资源页。
 */
const sysHint = computed(() => {
  const s = store.sys.stats;
  if (!s || !s.supported) return "";
  const mem = s.memTotal ? Math.round((s.memUsed / s.memTotal) * 100) : 0;
  return `CPU ${Math.round(s.cpuPct)}% · MEM ${mem}%`;
});

/** 当前会话的终端字符集（会话级配置，没配就是 UTF-8） */
const enc = computed(() => normalizeEncoding(activeSession.value?.encoding));
const encOpen = ref(false);

/**
 * 切字符集：写回会话配置（SSH 落 `sessions.json`，本地会话只改内存），
 * 正在连的终端换成新解码表即时生效，不用重连。
 */
function pickEncoding(id: string) {
  encOpen.value = false;
  if (store.activeTab) void setSessionEncoding(store.activeTab, id);
}
</script>

<template>
  <footer class="status-bar">
    <span class="item">
      <span class="dot" :class="dotClass"></span>
      {{ label }}
    </span>
    <template v-if="hostLabel">
      <span class="sep"></span>
      <span class="item host" :title="store.conn.banner || hostLabel">
        <span class="host-name tabular">{{ hostLabel }}</span>
      </span>
    </template>
    <template v-if="online && sftpLabel">
      <span class="sep"></span>
      <span class="item">{{ sftpLabel }}</span>
    </template>
    <span class="grow"></span>
    <template v-if="online">
      <div v-if="activeSession" class="enc-wrap">
        <button
          class="item enc-btn"
          :title="`终端字符集：${encodingLabel(enc)}（点击切换，只影响之后收到的输出）`"
          @click="encOpen = !encOpen"
        >
          {{ encodingLabel(enc) }}
        </button>
        <template v-if="encOpen">
          <div class="enc-mask" @click="encOpen = false"></div>
          <div class="enc-pop">
            <button
              v-for="e in TERM_ENCODINGS"
              :key="e.id"
              class="enc-opt"
              :class="{ 'enc-cur': e.id === enc }"
              @click="pickEncoding(e.id)"
            >
              <span>{{ e.label }}</span>
              <Check v-if="e.id === enc" :size="11" :stroke-width="2" />
            </button>
          </div>
        </template>
      </div>
      <span class="sep"></span>
      <span class="item">{{ store.conn.term }}</span>
    </template>
    <template v-if="hasTraffic">
      <span class="sep"></span>
      <span class="item tabular">{{ speed }}</span>
    </template>
    <span v-if="sysHint" class="sys-wrap">
      <span class="sep"></span>
      <button class="item sys-hint tabular" title="打开资源监控" @click="openSysPanel()">
        {{ sysHint }}
      </button>
    </span>
  </footer>
</template>

<style scoped>
.status-bar {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: var(--h-statusbar);
  padding: 0 var(--pad-panel-x);
  border-top: 1px solid var(--c-border-subtle);
  background: var(--c-bg-surface);
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.item {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
}
.sep {
  width: 1px;
  height: 10px;
  background: var(--c-border-strong);
}

/* 主机串可以很长（域名 / IPv6），给个上限，超出省略，完整值和 banner 走 tooltip */
.host {
  max-width: 320px;
  min-width: 0;
  overflow: hidden;
}
.host-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.grow {
  flex: 1 1 auto;
}

.sys-wrap {
  display: inline-flex;
  align-items: center;
  gap: var(--s-2);
}

/* ---------------- 终端字符集 ---------------- */
.enc-wrap {
  position: relative;
  display: inline-flex;
}
.enc-btn {
  padding: 0 4px;
  height: 16px;
  border-radius: var(--r-xs);
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.enc-btn:hover {
  background: var(--c-bg-hover);
  color: var(--c-accent);
}
.enc-mask {
  position: fixed;
  inset: 0;
  z-index: 35;
}
/* 状态栏贴着窗口底部，下拉只能往上翻 */
.enc-pop {
  position: absolute;
  right: 0;
  bottom: calc(100% + 6px);
  z-index: 36;
  min-width: 132px;
  padding: 4px;
  background: var(--glass-specular), var(--glass-bg-elevated);
  -webkit-backdrop-filter: var(--glass-blur-strong);
  backdrop-filter: var(--glass-blur-strong);
  border-radius: var(--r-sm);
  box-shadow:
    var(--rim-inset),
    0 0 0 1px var(--glass-rim),
    var(--shadow-float-sm);
}
.enc-opt {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--s-2);
  width: 100%;
  height: 26px;
  padding: 0 8px;
  border-radius: var(--r-xs);
  text-align: left;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.enc-opt:hover {
  background: var(--c-accent-soft);
  color: var(--c-accent);
}
.enc-cur {
  color: var(--c-accent);
}

.sys-hint {
  padding: 0 4px;
  height: 16px;
  border-radius: var(--r-xs);
  font-size: var(--fs-11);
  color: var(--c-text-secondary);
}
.sys-hint:hover {
  background: var(--c-bg-hover);
  color: var(--c-accent);
}

/* 窄窗优先级：先牺牲这条缩略指标，它随时能点抽屉里的资源页看 */
@media (max-width: 1080px) {
  .sys-wrap {
    display: none;
  }
  .host {
    max-width: 180px;
  }
}
</style>
