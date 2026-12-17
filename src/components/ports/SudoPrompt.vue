<script setup lang="ts">
/**
 * 一行 sudo 口令输入：把「网络」页的采集临时提到 root 跑。
 *
 * 为什么值得单独做个组件：端口页的「进程名需 root」和防火墙页的「需要 root」
 * 是同一件事的两种表现，输入框长得一样、行为也一样 —— 填完立刻重采一次，通过
 * 就记进内存（`stores/sudo.ts`），之后的 10 秒 / 30 秒轮询自动带上，用户不用
 * 每轮再填。
 *
 * 只读：这条口令只喂给探测脚本，永远不用于改规则、动服务。
 */

import { computed, ref, watch } from "vue";

import { refreshFirewall, refreshPorts, setSudo, store } from "../../store";

const pw = ref("");
const busy = ref(false);
const err = ref("");

/** 换了台机器就清空输入与报错，别把上一台的口令留在框里 */
watch(
  () => store.conn.sessionId,
  () => {
    pw.value = "";
    err.value = "";
    busy.value = false;
  }
);

const canGo = computed(() => Boolean(pw.value) && !busy.value);

async function apply() {
  const id = store.conn.sessionId;
  if (!id || !pw.value || busy.value) return;

  busy.value = true;
  err.value = "";
  setSudo(id, pw.value);
  try {
    await refreshPorts();
    await refreshFirewall();
    // 口令错 / 不在 sudoers 里，Rust 侧会抛错，两个 store 都会把原因留在 error 上
    const reason = messageOf();
    if (reason) {
      setSudo(id, "");
      err.value = reason;
    } else {
      // 成功就把框清掉：界面上不留明文口令
      pw.value = "";
    }
  } finally {
    busy.value = false;
  }
}

/** sudo 相关的失败原因；没有就返回空串 */
function messageOf() {
  const both = `${store.fw.error} ${store.ports.error}`;
  if (/sudo/i.test(both)) {
    return store.fw.error || store.ports.error || "sudo 口令没通过";
  }
  return "";
}
</script>

<template>
  <div class="sudo">
    <input
      v-model="pw"
      type="password"
      class="sudo-in"
      placeholder="sudo 口令"
      :disabled="busy"
      autocomplete="off"
      spellcheck="false"
      title="当前账号的 sudo 口令，只在这次运行里记住，不写盘、不进凭据库"
      @keydown.enter.prevent="apply()"
    />
    <button class="sudo-go" :disabled="!canGo" @click="apply()">
      {{ busy ? "读取中…" : "以 root 读取" }}
    </button>
    <span v-if="err" class="sudo-err" :title="err">{{ err }}</span>
  </div>
</template>

<style scoped>
.sudo {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  padding: var(--s-2) var(--s-3);
  background: var(--c-bg-subtle);
  border-bottom: 1px solid var(--c-border-subtle);
}

.sudo-in {
  flex: 1;
  min-width: 0;
  height: 24px;
  padding: 0 var(--s-2);
  font: inherit;
  font-size: var(--fs-12);
  color: var(--c-text-primary);
  background: var(--c-bg-base);
  border: 1px solid var(--c-border-strong);
  border-radius: var(--r-xs);
  outline: none;
}

.sudo-in:focus {
  border-color: var(--c-accent);
  box-shadow: 0 0 0 2px var(--c-accent-soft);
}

.sudo-go {
  flex: none;
  height: 24px;
  padding: 0 var(--s-2);
  font: inherit;
  font-size: var(--fs-12);
  color: var(--c-accent);
  background: var(--c-accent-soft);
  border: 1px solid transparent;
  border-radius: var(--r-xs);
  cursor: pointer;
}

.sudo-go:disabled {
  color: var(--c-text-tertiary);
  background: var(--c-bg-hover);
  cursor: default;
}

.sudo-go:not(:disabled):hover {
  border-color: var(--c-accent);
}

.sudo-err {
  flex: none;
  max-width: 46%;
  overflow: hidden;
  font-size: var(--fs-11);
  color: var(--c-danger);
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
