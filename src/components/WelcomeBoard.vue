<script setup lang="ts">
/**
 * 终端区的「没有标签」状态：一份轻量的欢迎页。
 *
 * 为什么不再直接铺主机库：左列已经有了会话树，再摆一张带 196px 分组树的宽表，
 * 同一屏里会出现两棵树 —— 一棵在左列、一棵在中间，点哪个都能筛机器，用户得先
 * 分辨它们是不是一回事。这里只留三件事：快速连接、四个最常用的入口、最近连过的
 * 几台。要管理（编辑 / 删除 / 分组 / 导入导出）就去「主机库」，那是它的正职。
 */

import { computed, ref } from "vue";
import { FileDown, Plus, Server, SquareTerminal, Terminal, X, Zap } from "lucide-vue-next";

import OsIcon from "./common/OsIcon.vue";
import LocalTermDialog from "./LocalTermDialog.vue";
import { openSession, quickConnect, store } from "../store";
import { isImeEnter } from "../utils/keyboard";
import { recentRows } from "../utils/hostTree";
import type { SessionMeta } from "../types";

const quick = ref("");
const quickErr = ref("");
const localOpen = ref(false);

const recent = computed(() => recentRows(store.sessions, store.ui.recent, 6));
const onlineCount = computed(() => store.tabs.filter((t) => t.status === "online").length);

/** 回车即连：已有同一台机器就开已有会话，否则开临时标签（逻辑全在 store 里） */
async function doQuick() {
  if (!quick.value.trim()) return;
  const r = await quickConnect(quick.value);
  if (!r.ok) {
    quickErr.value = r.error ?? "地址格式不对";
    return;
  }
  quick.value = "";
  quickErr.value = "";
}

function onQuickEnter(e: KeyboardEvent) {
  // 中文输入法按回车是在选词，不能拿半截拼音去连接
  if (isImeEnter(e)) return;
  void doQuick();
}

function createNew() {
  store.ui.editing = null;
  store.ui.newSessionOpen = true;
}

/** 打开一台最近用过的机器：标签已经在就直接切过去 */
function connect(s: SessionMeta) {
  openSession(s);
}

function tabState(id: string): "online" | "offline" | "" {
  const t = store.tabs.find((x) => x.id === id);
  return t ? (t.status === "online" ? "online" : "offline") : "";
}
</script>

<template>
  <div class="welcome">
    <div class="wc-inner">
      <div class="wc-brand">
        <span class="wc-mark">
          <SquareTerminal :size="20" :stroke-width="1.5" />
        </span>
        <div class="wc-title">
          <h1>CoreTerm</h1>
          <p>连一台机器，或者直接开始敲命令。</p>
        </div>
      </div>

      <!-- 快速连接：整个欢迎页最先该被看到的东西 -->
      <label class="wc-quick" :class="{ bad: !!quickErr }">
        <Zap :size="14" :stroke-width="1.6" class="wc-quick-ico" />
        <input
          v-model="quick"
          placeholder="user@host[:port] 回车直连，或 ssh:// 与 IPv6 方括号"
          spellcheck="false"
          aria-label="快速连接"
          @keydown.enter="onQuickEnter"
          @keydown.esc="
            quick = '';
            quickErr = '';
          "
        />
        <button
          v-if="quick"
          class="wc-clear"
          title="清空"
          aria-label="清空"
          @click="
            quick = '';
            quickErr = '';
          "
        >
          <X :size="12" :stroke-width="1.5" />
        </button>
      </label>
      <p v-if="quickErr" class="wc-err">{{ quickErr }}</p>

      <div class="wc-actions">
        <button class="wc-btn primary" @click="createNew">
          <Plus :size="13" :stroke-width="1.6" />
          新建主机
        </button>
        <button class="wc-btn" @click="localOpen = true">
          <Terminal :size="13" :stroke-width="1.6" />
          本地终端
        </button>
        <button class="wc-btn" @click="store.ui.sshImportOpen = true">
          <FileDown :size="13" :stroke-width="1.6" />
          导入 ~/.ssh/config
        </button>
        <button class="wc-btn" @click="store.ui.workView = 'hosts'">
          <Server :size="13" :stroke-width="1.6" />
          主机库 {{ store.sessions.length }}
        </button>
      </div>

      <!-- 最近连接：最多 6 台，多了也没人在这页里挑 -->
      <section v-if="recent.length" class="wc-recent">
        <h2>
          最近连接
          <span v-if="onlineCount" class="wc-live">· {{ onlineCount }} 台在线</span>
        </h2>
        <div class="wc-grid">
          <button
            v-for="s in recent"
            :key="s.id"
            class="wc-host"
            :title="`${s.user}@${s.host}`"
            @click="connect(s)"
          >
            <span class="wc-dot" :class="tabState(s.id)"></span>
            <OsIcon
              v-if="s.kind !== 'local'"
              :os="s.os"
              :distro="s.osDistro"
              :size="14"
              class="wc-os"
            />
            <Terminal v-else :size="14" :stroke-width="1.5" class="wc-os" />
            <span class="wc-hname">{{ s.name }}</span>
            <span class="wc-haddr">{{ s.user }}@{{ s.host }}</span>
          </button>
        </div>
      </section>

      <p v-else class="wc-hint">
        还没有主机。点「新建主机」填地址，或从 <code>~/.ssh/config</code> 导入。
      </p>

      <div class="wc-keys">
        <span><kbd>Ctrl</kbd><kbd>T</kbd> 新建</span>
        <span><kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>B</kbd> 左列</span>
        <span><kbd>Ctrl</kbd><kbd>J</kbd> 工具面板</span>
        <span><kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>F</kbd> 主机库搜索</span>
      </div>
    </div>

    <LocalTermDialog :open="localOpen" @close="localOpen = false" />
  </div>
</template>

<style scoped>
.welcome {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  overflow: auto;
  padding: var(--s-6);
  background: var(--c-bg-surface);
  /* 窄终端里最近连接从两列掉成一列 */
  container-type: inline-size;
}

/* 内容不铺满：一行拉到 900px 宽，读起来要甩脖子 */
.wc-inner {
  width: 100%;
  max-width: 560px;
  display: flex;
  flex-direction: column;
  gap: var(--s-3);
}

.wc-brand {
  display: flex;
  align-items: center;
  gap: var(--s-3);
  margin-bottom: var(--s-1);
}
.wc-mark {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 38px;
  height: 38px;
  border-radius: var(--r-md);
  background: var(--c-accent-soft);
  color: var(--c-accent);
}
.wc-title h1 {
  margin: 0;
  font-size: var(--fs-18);
  font-weight: 600;
  letter-spacing: 0.2px;
  color: var(--c-text-primary);
}
.wc-title p {
  margin: 2px 0 0;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}

.wc-quick {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 36px;
  padding: 0 10px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-md);
  background: var(--c-bg-subtle);
  color: var(--c-text-tertiary);
  transition:
    border-color var(--dur-fast) var(--ease),
    background var(--dur-fast) var(--ease);
}
.wc-quick:focus-within {
  border-color: var(--c-accent);
  background: var(--c-bg-surface);
}
.wc-quick.bad {
  border-color: var(--c-danger);
}
.wc-quick-ico {
  flex: 0 0 auto;
}
.wc-quick input {
  flex: 1 1 auto;
  min-width: 0;
  height: 100%;
  border: 0;
  background: transparent;
  font-size: var(--fs-13);
  color: var(--c-text-primary);
}
.wc-quick input::placeholder {
  color: var(--c-text-tertiary);
}
.wc-clear {
  display: flex;
  flex: 0 0 auto;
  color: var(--c-text-tertiary);
}
.wc-clear:hover {
  color: var(--c-text-primary);
}

.wc-err {
  margin: -6px 0 0;
  font-size: var(--fs-11);
  color: var(--c-danger);
}

.wc-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.wc-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 10px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-sm);
  background: var(--c-bg-surface);
  color: var(--c-text-secondary);
  font-size: var(--fs-12);
  transition:
    background var(--dur-fast) var(--ease),
    color var(--dur-fast) var(--ease),
    border-color var(--dur-fast) var(--ease);
}
.wc-btn:hover {
  color: var(--c-text-primary);
  background: var(--c-bg-hover);
}
.wc-btn.primary {
  border-color: transparent;
  background: var(--c-accent);
  color: #fff;
}
.wc-btn.primary:hover {
  filter: brightness(1.06);
  color: #fff;
}

.wc-recent {
  margin-top: var(--s-2);
}
.wc-recent h2 {
  margin: 0 0 6px;
  font-size: var(--fs-11);
  font-weight: 600;
  letter-spacing: 0.4px;
  color: var(--c-text-tertiary);
}
.wc-live {
  font-weight: 400;
  letter-spacing: 0;
}

/* 两列：一台机器一行到 560px 就太长了，地址会飘到很远的地方 */
.wc-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 4px;
}
@container (max-width: 460px) {
  .wc-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}

.wc-host {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  height: 30px;
  padding: 0 8px;
  border-radius: var(--r-sm);
  border: 1px solid transparent;
  color: var(--c-text-secondary);
  text-align: left;
}
.wc-host:hover {
  background: var(--c-bg-hover);
  border-color: var(--c-border-subtle);
}
.wc-os {
  flex: 0 0 auto;
  color: var(--c-text-tertiary);
}
.wc-hname {
  flex: 0 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
}
.wc-haddr {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  text-align: right;
}

/* 小灯：和左列会话树、终端页签同一套含义 —— 亮=已连接，暗=开着但断着 */
.wc-dot {
  flex: 0 0 auto;
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: transparent;
}
.wc-dot.online {
  background: var(--c-success);
}
.wc-dot.offline {
  background: var(--c-border-strong);
}

.wc-hint {
  margin: 0;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}
.wc-hint code {
  padding: 1px 4px;
  border-radius: var(--r-xs);
  background: var(--c-bg-subtle);
  font-size: var(--fs-11);
}

.wc-keys {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 14px;
  margin-top: var(--s-2);
  padding-top: var(--s-3);
  border-top: 1px solid var(--c-border-subtle);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.wc-keys kbd {
  display: inline-block;
  min-width: 16px;
  padding: 0 4px;
  margin-right: 2px;
  border: 1px solid var(--c-border-subtle);
  border-radius: var(--r-xs);
  background: var(--c-bg-subtle);
  font-family: inherit;
  font-size: 10px;
  line-height: 15px;
  text-align: center;
  color: var(--c-text-secondary);
}
</style>
