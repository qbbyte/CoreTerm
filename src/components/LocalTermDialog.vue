<script setup lang="ts">
/**
 * 本地终端选择器：列出本机可用的 shell（Windows 含各 WSL 发行版）。
 *
 * 打开时才探测：`wsl -l -q` 要起子进程，没必要在应用启动时付这个开销。
 * 选中即开标签，不做「先建会话再连接」两步 —— 本地终端没有地址与凭据可填。
 */

import { ref, watch } from "vue";
import { Terminal } from "lucide-vue-next";
import { localShells } from "../api/localterm";
import { createLocalSession } from "../store";
import type { LocalShellOption } from "../types";
import { errText } from "../utils/error";
import ModalDialog from "./common/ModalDialog.vue";

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();

const shells = ref<LocalShellOption[]>([]);
const busy = ref(false);
const err = ref("");

async function load() {
  busy.value = true;
  err.value = "";
  try {
    shells.value = await localShells();
  } catch (e) {
    err.value = errText(e, "探测本机 shell 失败");
  } finally {
    busy.value = false;
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) void load();
  }
);

function pick(shell: LocalShellOption) {
  createLocalSession(shell);
  emit("close");
}
</script>

<template>
  <ModalDialog
    :open="open"
    width="380px"
    :z-index="110"
    aria-label="本地终端"
    @close="emit('close')"
  >
    <header class="ltd-head">
      <Terminal :size="15" :stroke-width="1.5" class="ltd-ico" />
      <span class="ltd-title">本地终端</span>
      <span class="ltd-sub">本机 shell · 不经过 SSH</span>
    </header>

    <div class="ltd-body">
      <p v-if="busy" class="ltd-note">正在探测本机 shell…</p>
      <p v-else-if="err" class="ltd-err">{{ err }}</p>
      <p v-else-if="!shells.length" class="ltd-note">
        没找到可用的 shell。Windows 上至少有 cmd，如果连它都不在，请检查系统环境。
      </p>
      <div v-else class="ltd-list">
        <button v-for="s in shells" :key="s.id" class="ltd-row" @click="pick(s)">
          <Terminal :size="13" :stroke-width="1.5" class="ltd-row-ico" />
          <span class="ltd-name ellipsis">{{ s.label }}</span>
          <span v-if="s.wsl" class="ltd-tag">WSL</span>
          <span class="ltd-id ellipsis">{{ s.id }}</span>
        </button>
      </div>
    </div>

    <footer class="ltd-foot">
      <button class="btn-ghost" @click="emit('close')">取消</button>
    </footer>
  </ModalDialog>
</template>

<style scoped>
/* 外壳（遮罩、卡片、Esc、焦点圈定）走 components/common/ModalDialog.vue */
.ltd-head {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: 44px;
  padding: 0 var(--pad-dialog-x);
  border-bottom: 1px solid var(--c-border-subtle);
}
.ltd-ico {
  color: var(--c-accent);
}
.ltd-title {
  font-size: var(--fs-14);
  font-weight: 600;
}
.ltd-sub {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.ltd-body {
  max-height: 320px;
  overflow-y: auto;
  padding: var(--s-2) var(--pad-dialog-x);
}

.ltd-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.ltd-row {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: 32px;
  padding: 0 8px;
  border-radius: var(--r-sm);
  text-align: left;
  color: var(--c-text-secondary);
}
.ltd-row:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}
.ltd-row-ico {
  flex: 0 0 auto;
  color: var(--c-accent);
}
.ltd-name {
  flex: 0 1 auto;
  min-width: 0;
  font-size: var(--fs-12);
}
.ltd-tag {
  flex: 0 0 auto;
  padding: 0 4px;
  border-radius: var(--r-xs);
  background: var(--c-accent-soft);
  color: var(--c-accent);
  font-size: 9px;
  line-height: 14px;
}
.ltd-id {
  flex: 1 1 auto;
  min-width: 0;
  font-size: 10px;
  color: var(--c-text-tertiary);
  text-align: right;
}

.ltd-note {
  margin: 0;
  padding: 6px 0;
  font-size: var(--fs-11);
  line-height: 1.6;
  color: var(--c-text-tertiary);
}
.ltd-err {
  margin: 0;
  padding: 6px 8px;
  border-radius: var(--r-sm);
  background: var(--c-danger-soft);
  color: var(--c-danger);
  font-size: var(--fs-11);
  line-height: 1.5;
}

.ltd-foot {
  display: flex;
  justify-content: flex-end;
  padding: var(--s-2) var(--pad-dialog-x) var(--s-3);
}
</style>
