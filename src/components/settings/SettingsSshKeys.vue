<script setup lang="ts">
/**
 * 设置 · 密钥：应用托管的 SSH 密钥。
 *
 * 只展示与复制公钥，私钥内容不出后端；生成的密钥落在应用数据目录的 `keys/` 下，
 * 用「私钥认证」的会话可以直接选这里的文件。
 *
 * 部署按钮写的是已连接主机的 `~/.ssh/authorized_keys`：先随便用密码或已有私钥
 * 连上目标机器，再回来点一下，之后就能改用新密钥登录。
 */

import { computed, onMounted, ref } from "vue";
import { Check, Copy, Eye, EyeOff, KeyRound, Plus, ShieldCheck, Upload } from "lucide-vue-next";
import { store } from "../../store";
import { sshKeyDeploy, sshKeyGenerate, sshKeyList } from "../../api/key";
import type { SshKeyInfo } from "../../types";
import { errText } from "../../utils/error";

const keys = ref<SshKeyInfo[]>([]);
const loading = ref(true);
const loadErr = ref("");

const newName = ref("id_ed25519");
const generating = ref(false);
const genErr = ref("");

/** 展开查看完整公钥的密钥名（同时只展开一把） */
const expanded = ref("");
const copied = ref("");

const selected = ref("");
const target = ref("");
const deploying = ref(false);
const deployMsg = ref("");
const deployErr = ref("");

/** 已连上的主机：部署只能写进一条活着的会话 */
const online = computed(() =>
  store.tabs
    .map((t) => ({ name: t.name, sessionId: store.conns[t.id]?.sessionId ?? "" }))
    .filter((x) => x.sessionId)
);

/** 选择框没有显式选择时默认第一台，避免用户还要多点一次 */
const effectiveTarget = computed(() => target.value || online.value[0]?.sessionId || "");
const current = computed(() => keys.value.find((k) => k.name === selected.value));

async function reload() {
  loading.value = true;
  loadErr.value = "";
  try {
    keys.value = await sshKeyList();
    if (!keys.value.some((k) => k.name === selected.value)) {
      selected.value = keys.value[0]?.name ?? "";
    }
  } catch (e) {
    loadErr.value = errText(e, "读取密钥目录失败");
  } finally {
    loading.value = false;
  }
}

onMounted(reload);

async function generate() {
  if (generating.value) return;
  generating.value = true;
  genErr.value = "";
  try {
    const info = await sshKeyGenerate(newName.value.trim());
    await reload();
    selected.value = info.name;
    expanded.value = info.name;
    // 新的名字往后顺延，连点两次不会撞到已存在的文件
    newName.value = `${info.name}_${keys.value.length + 1}`;
  } catch (e) {
    genErr.value = errText(e, "生成密钥失败");
  } finally {
    generating.value = false;
  }
}

async function copy(text: string, label: string) {
  try {
    await navigator.clipboard.writeText(text);
    copied.value = label;
    setTimeout(() => (copied.value = ""), 1200);
  } catch {
    copied.value = "";
  }
}

async function deploy() {
  const key = current.value;
  const sid = effectiveTarget.value;
  if (!key || !sid || deploying.value) return;
  deploying.value = true;
  deployMsg.value = "";
  deployErr.value = "";
  try {
    deployMsg.value = await sshKeyDeploy(sid, key.privatePath);
  } catch (e) {
    deployErr.value = errText(e, "部署公钥失败");
  } finally {
    deploying.value = false;
  }
}
</script>

<template>
  <div class="sec">我的密钥</div>
  <div class="card">
    <p v-if="loading" class="row-empty">正在读取…</p>
    <p v-else-if="loadErr" class="row-empty err-text">{{ loadErr }}</p>
    <p v-else-if="!keys.length" class="row-empty">
      还没有密钥。下方生成一把，或把系统 ~/.ssh 里的私钥路径直接填进会话。
    </p>
    <div v-for="k in keys" :key="k.name" class="key">
      <div class="key-head">
        <span class="sico">
          <KeyRound :size="12" :stroke-width="1.5" />
        </span>
        <button class="key-name" :title="k.privatePath" @click="selected = k.name">
          <span>{{ k.name }}</span>
          <em v-if="selected === k.name">当前</em>
        </button>
        <span class="fp mono">{{ k.fingerprint }}</span>
      </div>
      <pre v-if="expanded === k.name" class="pubkey mono">{{ k.publicKey }}</pre>
      <div class="key-acts">
        <button class="act" @click="expanded = expanded === k.name ? '' : k.name">
          <component :is="expanded === k.name ? EyeOff : Eye" :size="12" :stroke-width="1.5" />
          {{ expanded === k.name ? "收起" : "查看公钥" }}
        </button>
        <button class="act" @click="copy(k.publicKey, k.name)">
          <component :is="copied === k.name ? Check : Copy" :size="12" :stroke-width="1.5" />
          {{ copied === k.name ? "已复制" : "复制公钥" }}
        </button>
        <button class="act" :disabled="selected === k.name" @click="selected = k.name">
          <ShieldCheck :size="12" :stroke-width="1.5" />
          {{ selected === k.name ? "待部署" : "选它部署" }}
        </button>
      </div>
    </div>
  </div>

  <p class="note">
    私钥只存在应用的密钥目录里，界面只暴露公钥。改用密钥登录前，先把公钥写进远端
    <span class="mono">~/.ssh/authorized_keys</span>。
  </p>

  <div class="sec">生成新密钥</div>
  <div class="card">
    <div class="gen">
      <input
        v-model="newName"
        class="kinput"
        placeholder="id_ed25519"
        spellcheck="false"
        @keyup.enter="generate"
      />
      <button class="primary" :disabled="generating" @click="generate">
        <Plus :size="12" :stroke-width="1.5" />
        {{ generating ? "生成中…" : "生成 ed25519" }}
      </button>
    </div>
    <p v-if="genErr" class="row-empty err-text">{{ genErr }}</p>
  </div>

  <p class="note">生成的私钥不设口令；需要口令保护的密钥请用 ssh-keygen 生成后在选择文件里指定。</p>

  <div class="sec">部署到主机</div>
  <div class="card">
    <div class="gen">
      <select
        class="kinput"
        :value="effectiveTarget"
        :disabled="!online.length"
        @change="target = ($event.target as HTMLSelectElement).value"
      >
        <option v-if="!online.length" value="">暂无已连接的主机</option>
        <option v-for="h in online" :key="h.sessionId" :value="h.sessionId">{{ h.name }}</option>
      </select>
      <button
        class="primary"
        :disabled="!current || !effectiveTarget || deploying"
        @click="deploy"
      >
        <Upload :size="12" :stroke-width="1.5" />
        {{ deploying ? "写入中…" : "写入 authorized_keys" }}
      </button>
    </div>
    <p v-if="current" class="row-empty">
      将部署 <span class="mono">{{ current.name }}</span> 的公钥；目标须已在终端里连上。
    </p>
    <p v-if="deployMsg" class="row-empty ok-text">{{ deployMsg }}</p>
    <p v-if="deployErr" class="row-empty err-text">{{ deployErr }}</p>
  </div>

  <p class="note">
    写入是幂等的：同一把公钥重复部署不会追加第二行。命令只在远端 <span class="mono">~/.ssh</span>
    里操作（目录 700、文件 600），不改动已有的其它公钥。
  </p>
</template>

<style scoped>
/* 复用 settings.css 的 .sec / .card / .sico / .note / .mono，只补密钥页自己的排布 */
.row-empty {
  margin: 0;
  padding: 12px;
  font-size: 11.5px;
  line-height: 1.65;
  color: var(--c-text-tertiary);
}
.err-text {
  color: var(--c-danger);
}
.ok-text {
  color: var(--c-success);
}
.key {
  padding: 10px 12px 12px;
}
.key + .key {
  border-top: 1px solid var(--c-bg-hover);
}
.key-head {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.key-name {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: 13px;
  color: var(--c-text-primary);
}
.key-name em {
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--c-accent-soft);
  font-style: normal;
  font-size: 10px;
  color: var(--c-accent);
}
.fp {
  margin-left: auto;
  max-width: 44%;
  overflow: hidden;
  font-size: 11px;
  color: var(--c-text-tertiary);
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pubkey {
  margin: 8px 0 0;
  padding: 7px 9px;
  border-radius: 6px;
  background: var(--c-bg-subtle);
  font-size: 11px;
  line-height: 1.55;
  color: var(--c-text-secondary);
  white-space: pre-wrap;
  word-break: break-all;
  user-select: text;
}
.key-acts {
  display: flex;
  gap: 6px;
  margin-top: 8px;
}
.act {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 24px;
  padding: 0 8px;
  border: 1px solid var(--c-border-subtle);
  border-radius: 6px;
  font-size: 11px;
  color: var(--c-text-secondary);
  transition:
    border-color var(--dur-fast),
    color var(--dur-fast),
    background var(--dur-fast);
}
.act:hover:not(:disabled) {
  border-color: var(--c-accent);
  color: var(--c-accent);
  background: var(--c-accent-soft);
}
.act:disabled {
  cursor: default;
  opacity: 0.55;
}

.gen {
  display: flex;
  gap: 8px;
  padding: 12px;
}
.kinput {
  flex: 1 1 auto;
  min-width: 0;
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--c-field-border);
  border-radius: 7px;
  background: var(--c-field-bg);
  font-size: 12.5px;
  color: var(--c-text-primary);
  outline: none;
}
.kinput:focus {
  border-color: var(--c-accent);
}
.kinput:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
.primary {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 12px;
  flex: 0 0 auto;
  border-radius: 7px;
  background: var(--c-accent);
  font-size: 12.5px;
  color: var(--c-on-accent);
}
.primary:hover:not(:disabled) {
  background: var(--c-accent-hover);
}
.primary:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}
</style>
