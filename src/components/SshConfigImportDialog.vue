<script setup lang="ts">
/**
 * 从 `~/.ssh/config` 导入会话。
 *
 * 后端只做解析（只读），写入走逐条 `session_upsert`：某一条失败不影响其余，
 * 用户也可以只勾其中几台。与已有会话重名时自动加 `(2)` 后缀，
 * 认证方式按有没有 IdentityFile 猜：有私钥就走 key，否则走密码。
 */

import { computed, ref, watch } from "vue";
import { AlertTriangle, KeyRound, Network, Upload, X } from "lucide-vue-next";
import { sessionUpsert, sshConfigScan } from "../api/session";
import { store } from "../store";
import type { ProxyConfig, SessionMeta, SshConfigScan, SshHost } from "../types";
import { errText } from "../utils/error";
import ModalDialog from "./common/ModalDialog.vue";

const scan = ref<SshConfigScan | null>(null);
const loading = ref(false);
const busy = ref(false);
const err = ref("");
/** 选中的 alias（后端已按别名去重，可以直接当 key） */
const picked = ref<string[]>([]);

const hosts = computed(() => scan.value?.hosts ?? []);

/** 已经存在的会话：同名或同 用户@主机:端口 都算重复 */
function dupOf(h: SshHost): boolean {
  const name = h.alias.toLowerCase();
  const target = `${h.user}@${h.hostName}:${h.port}`.toLowerCase();
  return store.sessions.some(
    (s) => s.name.toLowerCase() === name || `${s.user}@${s.host}:${s.port}`.toLowerCase() === target
  );
}

const dupCount = computed(() => hosts.value.filter((h) => dupOf(h)).length);

function toggle(alias: string) {
  picked.value = picked.value.includes(alias)
    ? picked.value.filter((a) => a !== alias)
    : [...picked.value, alias];
}

const allPicked = computed(
  () => hosts.value.length > 0 && picked.value.length === hosts.value.length
);

function toggleAll() {
  picked.value = allPicked.value ? [] : hosts.value.map((h) => h.alias);
}

/**
 * `ProxyJump` 解析成跳板配置：`[user@]host[:port]`，逗号分隔即多跳，顺序保持原样
 * （最外层在前）。只给一跳时仍写成 `jump`，与老数据同形；多跳写 `chain`。
 * 跳板密码不在这里填，连接时会去系统凭据库取，取不到就现场问。
 */
function parseJump(raw: string): ProxyConfig | null {
  const hops = raw
    .split(",")
    .map((part) => part.trim())
    .filter(Boolean)
    .map((it) => {
      const at = it.lastIndexOf("@");
      const user = at >= 0 ? it.slice(0, at) : "";
      const rest = at >= 0 ? it.slice(at + 1) : it;
      // 只按最后一个冒号切，避免把 IPv6 地址里的冒号当端口分隔
      const colon = rest.lastIndexOf(":");
      const host = colon > 0 ? rest.slice(0, colon) : rest;
      const port = colon > 0 ? Number(rest.slice(colon + 1)) : 22;
      return {
        host,
        port: Number.isFinite(port) && port > 0 ? port : 22,
        user: user || "root",
        savePassword: false,
      };
    })
    .filter((h) => h.host);
  if (!hops.length) return null;
  return hops.length === 1 ? { kind: "jump", ...hops[0] } : { kind: "chain", hops };
}

/** 重名时依次试 `名字 (2)`、`名字 (3)`…，不覆盖已有会话 */
function uniqueName(base: string): string {
  const used = new Set(store.sessions.map((s) => s.name));
  if (!used.has(base)) return base;
  let i = 2;
  while (used.has(`${base} (${i})`)) i += 1;
  return `${base} (${i})`;
}

async function submit() {
  if (busy.value) return;
  const list = hosts.value.filter((h) => picked.value.includes(h.alias));
  if (!list.length) {
    err.value = "至少选一台主机";
    return;
  }
  busy.value = true;
  err.value = "";
  const failures: string[] = [];
  for (const h of list) {
    const meta: SessionMeta = {
      id: crypto.randomUUID(),
      name: uniqueName(h.alias),
      group: "SSH Config",
      host: h.hostName,
      port: h.port || 22,
      user: h.user || "root",
      savePassword: false,
      authType: h.identityFile ? "key" : "password",
      keyPath: h.identityFile,
      proxy: parseJump(h.proxyJump),
    };
    try {
      store.sessions = await sessionUpsert(meta);
    } catch (e) {
      failures.push(`${h.alias}：${errText(e, "写入会话失败")}`);
    }
  }
  busy.value = false;
  if (failures.length) {
    err.value = `有 ${failures.length} 台导入失败 —— ${failures.join("；")}`;
    return;
  }
  close();
}

function close() {
  store.ui.sshImportOpen = false;
}

watch(
  () => store.ui.sshImportOpen,
  async (open) => {
    if (!open) return;
    scan.value = null;
    err.value = "";
    picked.value = [];
    busy.value = false;
    loading.value = true;
    try {
      const result = await sshConfigScan();
      scan.value = result;
      // 默认只勾还没导入过的，重复项留给用户自己决定
      picked.value = result.hosts.filter((h) => !dupOf(h)).map((h) => h.alias);
    } catch (e) {
      err.value = errText(e, "读取 SSH 配置失败");
    } finally {
      loading.value = false;
    }
  }
);
</script>

<template>
  <ModalDialog
    :open="store.ui.sshImportOpen"
    width="620px"
    aria-label="从 SSH 配置导入"
    max-height="min(72vh, 640px)"
    @close="close"
  >
    <header class="im-head">
      <span class="im-title">从 SSH 配置导入</span>
      <span class="im-path tabular">{{ scan?.path ?? "~/.ssh/config" }}</span>
      <button class="close" title="关闭（Esc）" @click="close">
        <X :size="15" :stroke-width="1.5" />
      </button>
    </header>

    <div v-if="loading" class="im-state">正在读取配置…</div>

    <template v-else>
      <div v-if="scan?.warnings.length" class="im-warn">
        <AlertTriangle :size="13" :stroke-width="1.5" />
        <div>
          <div v-for="(w, i) in scan.warnings" :key="i">{{ w }}</div>
        </div>
      </div>

      <div v-if="hosts.length" class="im-toolbar">
        <label class="check">
          <input type="checkbox" :checked="allPicked" @change="toggleAll" />
          <span>全选</span>
        </label>
        <span class="count tabular">
          已选 {{ picked.length }} / {{ hosts.length }}
          <template v-if="dupCount">· {{ dupCount }} 台已存在</template>
        </span>
      </div>

      <div class="im-list scroll-y">
        <label
          v-for="h in hosts"
          :key="h.alias"
          class="im-row"
          :class="{ on: picked.includes(h.alias) }"
        >
          <input type="checkbox" :checked="picked.includes(h.alias)" @change="toggle(h.alias)" />
          <span class="im-name ellipsis">{{ h.alias }}</span>
          <span class="im-addr tabular">{{ h.user }}@{{ h.hostName }}:{{ h.port }}</span>
          <span class="tags">
            <span v-if="h.identityFile" class="tag" title="使用 IdentityFile 认证">
              <KeyRound :size="10" :stroke-width="1.5" />
              私钥
            </span>
            <span v-if="h.proxyJump" class="tag" title="经由跳板机连接">
              <Network :size="10" :stroke-width="1.5" />
              跳板
            </span>
            <span v-if="h.proxyCommand" class="tag tag-warn" title="这一版不导入 ProxyCommand">
              代理命令
            </span>
            <span v-if="dupOf(h)" class="tag tag-dim">已存在</span>
          </span>
        </label>
      </div>

      <p v-if="!hosts.length" class="im-state">
        没有解析到可导入的主机。通配块（Host *）与 Match 块不会出现在这里。
      </p>

      <p v-if="err" class="im-err">{{ err }}</p>

      <p class="im-note">
        导入后会放在「SSH Config」分组。私钥路径已展开为绝对路径；跳板机密码不会写进配置，
        连接时从系统凭据库取。
      </p>
    </template>

    <footer class="im-foot">
      <button class="btn-ghost" @click="close">取消</button>
      <button class="btn-primary" :disabled="busy || loading || !picked.length" @click="submit">
        <Upload :size="13" :stroke-width="1.5" />
        {{ busy ? "导入中…" : `导入 ${picked.length} 台` }}
      </button>
    </footer>
  </ModalDialog>
</template>

<style scoped>
/* 外壳（遮罩、卡片、Esc、焦点圈定）走 components/common/ModalDialog.vue，这里只留内部布局 */
.im-head {
  display: flex;
  align-items: center;
  gap: var(--s-2);
  height: 44px;
  padding: 0 var(--pad-dialog-x);
  border-bottom: 1px solid var(--c-border-subtle);
}
.im-title {
  font-size: var(--fs-15);
  font-weight: 600;
}
.im-path {
  flex: 1 1 auto;
  min-width: 0;
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.close {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--r-sm);
  color: var(--c-text-tertiary);
}
.close:hover {
  background: var(--c-bg-hover);
  color: var(--c-text-primary);
}

.im-warn {
  display: flex;
  gap: 6px;
  margin: var(--s-2) var(--pad-dialog-x) 0;
  padding: 6px 8px;
  border-radius: var(--r-sm);
  background: color-mix(in srgb, var(--c-warning) 12%, transparent);
  color: var(--c-warning);
  font-size: var(--fs-11);
  line-height: 1.5;
}

.im-toolbar {
  display: flex;
  align-items: center;
  gap: var(--s-3);
  padding: var(--s-2) var(--pad-dialog-x);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
}
.check {
  display: flex;
  align-items: center;
  gap: 5px;
  cursor: default;
}
.count {
  margin-left: auto;
}

.im-list {
  flex: 1 1 auto;
  min-height: 120px;
  padding: 0 var(--s-2) var(--s-2);
}
.im-row {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 30px;
  padding: 0 var(--s-2);
  border-radius: var(--r-sm);
  font-size: var(--fs-12);
}
.im-row:hover {
  background: var(--c-bg-hover);
}
.im-row.on {
  background: var(--c-accent-soft);
}
.im-name {
  flex: 0 1 40%;
  min-width: 0;
}
.im-addr {
  flex: 1 1 auto;
  min-width: 0;
  color: var(--c-text-tertiary);
  font-size: var(--fs-11);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tags {
  display: flex;
  gap: 4px;
  flex: 0 0 auto;
}
.tag {
  display: flex;
  align-items: center;
  gap: 3px;
  height: 16px;
  padding: 0 5px;
  border-radius: 8px;
  background: var(--c-bg-sunken);
  color: var(--c-text-secondary);
  font-size: 10px;
}
.tag-warn {
  background: color-mix(in srgb, var(--c-warning) 16%, transparent);
  color: var(--c-warning);
}
.tag-dim {
  color: var(--c-text-disabled);
}

.im-state {
  padding: var(--s-6) var(--pad-dialog-x);
  text-align: center;
  font-size: var(--fs-12);
  color: var(--c-text-tertiary);
}
.im-err {
  margin: 0 var(--pad-dialog-x);
  font-size: var(--fs-11);
  color: var(--c-danger);
  line-height: 1.5;
}
.im-note {
  margin: 0;
  padding: var(--s-2) var(--pad-dialog-x);
  font-size: var(--fs-11);
  color: var(--c-text-tertiary);
  line-height: 1.5;
}

.im-foot {
  display: flex;
  justify-content: flex-end;
  gap: var(--s-2);
  padding: var(--s-3) var(--pad-dialog-x);
  border-top: 1px solid var(--c-border-subtle);
}
</style>
